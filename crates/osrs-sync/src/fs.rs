use std::io;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub size: u64,
    pub modified: Option<SystemTime>,
}

pub trait Fs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()>;
    /// `None` means the file is missing; a check that fails for any other reason is an
    /// error, never `None`.
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>>;
    /// `Ok(false)` when `p` is missing or is not a folder; a check that fails for any
    /// other reason is an error, never `Ok(false)`.
    fn is_dir(&self, p: &Path) -> io::Result<bool>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// `Some(warning)` carries a non-fatal warning.
    fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>>;
    fn game_running(&self) -> io::Result<bool>;
    /// Force-stops the game (Android: every profile). Not every side can.
    fn stop_game(&self) -> io::Result<()>;
    /// The names in directory `p` (files and folders, no `.`/`..`), in no set order.
    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>>;
    /// Removes folder `p` and everything in it. Only `ops::delete_account` calls this,
    /// after checking that `p` is exactly an account's `users/<id>` folder, its
    /// `current/<key>` copy folder or its `osrs_backups/<key>` backups folder.
    fn remove_dir_all(&self, p: &Path) -> io::Result<()>;
    /// Removes the plain file `p` (never a folder or a link). Only backup retention calls
    /// this: `retention::delete`, after checking that `p` is a parsed backup directly in
    /// an account's `osrs_backups/<key>` folder, and `retention::remove_stale_temps`, for a
    /// backup's leftover temporary file (`<parsed backup name>.osrs-tmp`) there. An `Fs` that can't remove
    /// files refuses (the default).
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("can't remove {}", p.display())))
    }
    /// Whether the root access this `Fs` needs works: `su` runs and is allowed. Plain file
    /// access needs none (`true`). Root access asks once and remembers the answer.
    fn root_ok(&self) -> bool {
        true
    }
    /// Forgets a remembered root check, so the next [`Fs::root_ok`] asks again
    /// ("Check again").
    fn recheck_root(&self) {}
    /// Why root access works but can't see the game's files, if it can't (the phone's
    /// `su` stays in the app's mount namespace). `None` when nothing is known to be wrong.
    fn root_note(&self) -> Option<String> {
        None
    }
}

/// A shared `Fs` is an `Fs` (the editor's tests hand one in-memory folder to every job).
impl<T: Fs + ?Sized> Fs for std::sync::Arc<T> {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        (**self).read(p)
    }
    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        (**self).write(p, data)
    }
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
        (**self).info(p)
    }
    fn is_dir(&self, p: &Path) -> io::Result<bool> {
        (**self).is_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        (**self).create_dir_all(p)
    }
    fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
        (**self).fix_app_perms(p)
    }
    fn game_running(&self) -> io::Result<bool> {
        (**self).game_running()
    }
    fn stop_game(&self) -> io::Result<()> {
        (**self).stop_game()
    }
    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
        (**self).list_dir(p)
    }
    fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        (**self).remove_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        (**self).remove_file(p)
    }
    fn root_ok(&self) -> bool {
        (**self).root_ok()
    }
    fn recheck_root(&self) {
        (**self).recheck_root()
    }
    fn root_note(&self) -> Option<String> {
        (**self).root_note()
    }
}

/// The official PC client's process. Verified on the user's PC (2026-12-03): the Jagex
/// Launcher runs `C:\Program Files (x86)\Jagex Launcher\Games\Old School
/// RuneScape\Client\osclient.exe`.
pub const PC_CLIENT_PROCESS: &str = "osclient.exe";

/// `CREATE_NO_WINDOW`: the release app has no console, so without this flag Windows
/// would open one for `tasklist` and flash it on screen.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether `tasklist /NH` output lists a process named `process` (case-insensitive):
/// a line whose first column is that image name. "INFO: No tasks are running…" lists none.
pub fn tasklist_lists(out: &str, process: &str) -> bool {
    out.lines().filter_map(|l| l.split_whitespace().next()).any(|image| image.eq_ignore_ascii_case(process))
}

/// What a file being written is called until it is complete: `<name>.osrs-tmp` in the same
/// folder, renamed over `<name>` at the end. No listing the app reads matches it (account
/// folders are digits, copies and backups have fixed or parsed `.dat` names), and the next
/// write to the same file replaces one left by a crash.
pub const TMP_SUFFIX: &str = ".osrs-tmp";

/// Where `p` is written before it is renamed over `p` (see [`TMP_SUFFIX`]).
pub fn tmp_path(p: &Path) -> std::path::PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(TMP_SUFFIX);
    s.into()
}

/// An error unless `p` is not a symlink (it may be missing): the app never reads or writes
/// through one.
fn not_a_symlink(p: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => Err(symlink_refused(p)),
        _ => Ok(()),
    }
}

fn symlink_refused(p: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("refusing to follow a symlink: {}", p.display()))
}

/// Writes `p` so that it is either the old file or the whole new one, never a part: `fill`
/// writes a fresh [`tmp_path`], which is synced to disk and then renamed over `p` (on
/// Windows too). On any failure the temporary file is removed and `p` is untouched.
fn write_atomic(p: &Path, fill: impl FnOnce(&mut std::fs::File) -> io::Result<()>) -> io::Result<()> {
    not_a_symlink(p)?;
    let tmp = tmp_path(p);
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let result = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        fill(&mut f)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, p)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub struct LocalFs;

impl Fs for LocalFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        not_a_symlink(p)?;
        std::fs::read(p)
    }
    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        use std::io::Write;
        write_atomic(p, |f| f.write_all(data))
    }
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_symlink() => Err(symlink_refused(p)),
            Ok(m) => Ok(Some(FileInfo { size: m.len(), modified: m.modified().ok() })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn is_dir(&self, p: &Path) -> io::Result<bool> {
        match std::fs::metadata(p) {
            Ok(m) => Ok(m.is_dir()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(p)
    }
    fn fix_app_perms(&self, _p: &Path) -> io::Result<Option<String>> {
        Ok(None)
    }
    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for e in std::fs::read_dir(p)? {
            // A name that isn't UTF-8 can't be an account id or one of our files.
            if let Ok(n) = e?.file_name().into_string() {
                names.push(n);
            }
        }
        Ok(names)
    }
    fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::remove_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_file() => std::fs::remove_file(p),
            Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a plain file: {}", p.display()))),
            Err(e) => Err(e),
        }
    }

    #[cfg(windows)]
    fn game_running(&self) -> io::Result<bool> {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {PC_CLIENT_PROCESS}"), "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if !out.status.success() {
            // Callers treat an error as "running", the safe answer.
            return Err(io::Error::other(format!("tasklist failed ({})", out.status)));
        }
        Ok(tasklist_lists(&String::from_utf8_lossy(&out.stdout), PC_CLIENT_PROCESS))
    }
    #[cfg(not(windows))]
    fn game_running(&self) -> io::Result<bool> {
        Ok(false)
    }
    fn stop_game(&self) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "force close is only for the phone"))
    }
}

#[cfg(any(test, feature = "testing"))]
pub use mem::MemFs;

#[cfg(any(test, feature = "testing"))]
mod mem {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;

    #[derive(Default)]
    struct State {
        files: BTreeMap<String, Vec<u8>>,
        dirs: BTreeSet<String>,
        running: bool,
        /// How many times `stop_game` was called.
        stops: usize,
        /// Root access is missing or refused (see `MemFs::set_root`).
        no_root: bool,
        /// What `root_note` says (see `MemFs::set_root_note`).
        root_note: Option<String>,
        fail_prefixes: Vec<String>,
        /// Reads and `info` fail under these (not as "not found"), as a refused `su` does.
        fail_read_prefixes: Vec<String>,
        /// Read as missing although `info` still sees them (see `MemFs::vanish_on_read`).
        vanish_on_read: Vec<String>,
        /// What `info` says a file was last modified (see `MemFs::set_modified`).
        modified: BTreeMap<String, std::time::SystemTime>,
    }

    /// In-memory `Fs` for tests. Paths are normalised to `/` separators.
    #[derive(Default)]
    pub struct MemFs {
        state: Mutex<State>,
    }

    fn norm(p: &str) -> String {
        let s = p.replace('\\', "/");
        if s.len() > 1 {
            s.trim_end_matches('/').to_string()
        } else {
            s
        }
    }

    fn pnorm(p: &Path) -> String {
        norm(&p.to_string_lossy())
    }

    fn parent(p: &str) -> Option<&str> {
        match p.rfind('/') {
            Some(0) if p.len() > 1 => Some("/"),
            Some(0) | None => None,
            Some(i) => Some(&p[..i]),
        }
    }

    fn add_dirs(st: &mut State, mut dir: &str) {
        loop {
            st.dirs.insert(dir.to_string());
            match parent(dir) {
                Some(p) => dir = p,
                None => break,
            }
        }
    }

    fn under(prefixes: &[String], p: &str) -> bool {
        prefixes.iter().any(|f| p == f || p.starts_with(&format!("{}/", f.trim_end_matches('/'))))
    }

    fn blocked(st: &State, p: &str) -> bool {
        under(&st.fail_prefixes, p)
    }

    fn denied() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, "MemFs: writes blocked")
    }

    impl MemFs {
        pub fn new() -> MemFs {
            MemFs::default()
        }
        /// Stores a file, creating parent directories implicitly.
        pub fn put(&self, p: &str, data: &[u8]) {
            let p = norm(p);
            let mut st = self.state.lock().unwrap();
            if let Some(par) = parent(&p) {
                add_dirs(&mut st, par);
            }
            st.files.insert(p, data.to_vec());
        }
        pub fn mkdir(&self, p: &str) {
            let p = norm(p);
            add_dirs(&mut self.state.lock().unwrap(), &p);
        }
        pub fn set_running(&self, r: bool) {
            self.state.lock().unwrap().running = r;
        }
        /// How many times `stop_game` was called.
        pub fn stops(&self) -> usize {
            self.state.lock().unwrap().stops
        }
        /// Whether root access works, as `Fs::root_ok` reports it (`true` by default).
        pub fn set_root(&self, ok: bool) {
            self.state.lock().unwrap().no_root = !ok;
        }
        /// What `Fs::root_note` says (`None` by default).
        pub fn set_root_note(&self, note: Option<&str>) {
            self.state.lock().unwrap().root_note = note.map(str::to_string);
        }
        /// Makes `write` and `create_dir_all` fail under `prefix`.
        pub fn fail_writes_under(&self, prefix: &str) {
            self.state.lock().unwrap().fail_prefixes.push(norm(prefix));
        }
        /// Makes `read`, `info`, `list_dir` and `is_dir` fail (not as "not found") under
        /// `prefix`.
        pub fn fail_reads_under(&self, prefix: &str) {
            self.state.lock().unwrap().fail_read_prefixes.push(norm(prefix));
        }
        /// Makes `read` of `p` find nothing while `info` still sees it: a file deleted
        /// between the two.
        pub fn vanish_on_read(&self, p: &str) {
            self.state.lock().unwrap().vanish_on_read.push(norm(p));
        }
        /// Makes `info` say `p` was last modified at `t` (else it says nothing).
        pub fn set_modified(&self, p: &str, t: std::time::SystemTime) {
            self.state.lock().unwrap().modified.insert(norm(p), t);
        }
        /// Deletes the file `p`, if there (a test's own change, not through `Fs`).
        pub fn remove(&self, p: &str) {
            self.state.lock().unwrap().files.remove(&norm(p));
        }
        pub fn get(&self, p: &str) -> Option<Vec<u8>> {
            self.state.lock().unwrap().files.get(&norm(p)).cloned()
        }
        pub fn paths(&self) -> Vec<String> {
            self.state.lock().unwrap().files.keys().cloned().collect()
        }
    }

    impl Fs for MemFs {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: reads blocked"));
            }
            if st.vanish_on_read.contains(&p) {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            st.files.get(&p).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
        fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
            let p = pnorm(p);
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &p) {
                return Err(denied());
            }
            if let Some(par) = parent(&p) {
                if !st.dirs.contains(par) {
                    return Err(io::Error::from(io::ErrorKind::NotFound));
                }
            }
            st.files.insert(p, data.to_vec());
            Ok(())
        }
        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: stat blocked"));
            }
            // A folder is there too, as `stat` says (size 0 here).
            let folder = st.dirs.contains(&p).then_some(FileInfo { size: 0, modified: None });
            let modified = st.modified.get(&p).copied();
            Ok(st.files.get(&p).map(|d| FileInfo { size: d.len() as u64, modified }).or(folder))
        }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: check blocked"));
            }
            Ok(st.dirs.contains(&p))
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            let p = pnorm(p);
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &p) {
                return Err(denied());
            }
            add_dirs(&mut st, &p);
            Ok(())
        }
        fn fix_app_perms(&self, _p: &Path) -> io::Result<Option<String>> {
            Ok(None)
        }
        fn game_running(&self) -> io::Result<bool> {
            Ok(self.state.lock().unwrap().running)
        }
        fn stop_game(&self) -> io::Result<()> {
            let mut st = self.state.lock().unwrap();
            st.stops += 1;
            st.running = false;
            Ok(())
        }
        fn root_ok(&self) -> bool {
            !self.state.lock().unwrap().no_root
        }
        fn root_note(&self) -> Option<String> {
            self.state.lock().unwrap().root_note.clone()
        }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: listing blocked"));
            }
            if !st.dirs.contains(&p) {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            let names: BTreeSet<String> = st
                .dirs
                .iter()
                .chain(st.files.keys())
                .filter(|c| parent(c) == Some(p.as_str()))
                .map(|c| c.rsplit('/').next().unwrap_or_default().to_string())
                .collect();
            Ok(names.into_iter().collect())
        }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            let p = pnorm(p);
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &p) {
                return Err(denied());
            }
            if !st.dirs.contains(&p) {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            let gone = |c: &String| under(std::slice::from_ref(&p), c);
            st.files.retain(|c, _| !gone(c));
            st.dirs.retain(|c| !gone(c));
            Ok(())
        }
        fn remove_file(&self, p: &Path) -> io::Result<()> {
            let p = pnorm(p);
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &p) {
                return Err(denied());
            }
            if st.dirs.contains(&p) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "MemFs: a folder"));
            }
            st.files.remove(&p).map(|_| ()).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_dir_names_children_only() {
        let fs = MemFs::new();
        fs.put("/u/1/a.dat", b"x");
        fs.mkdir("/u/2");
        fs.put("/u/f.dat", b"y");
        fs.put("/other/3/a.dat", b"z");
        assert_eq!(fs.list_dir(Path::new("/u")).unwrap(), vec!["1", "2", "f.dat"]);
        assert!(fs.list_dir(Path::new("/nope")).is_err());
    }

    #[test]
    fn tasklist_finds_the_pc_client() {
        assert_eq!(PC_CLIENT_PROCESS, "osclient.exe");
        let running = "\r\nosclient.exe                 14872 Console                    1    612,340 K\r\n";
        assert!(tasklist_lists(running, PC_CLIENT_PROCESS));
        assert!(tasklist_lists("OSClient.EXE  14872 Console  1  612,340 K\r\n", PC_CLIENT_PROCESS), "case-insensitive");
        assert!(!tasklist_lists("INFO: No tasks are running which match the specified criteria.\r\n", PC_CLIENT_PROCESS));
        assert!(!tasklist_lists("", PC_CLIENT_PROCESS));
        // Another process whose name merely contains it is not the client.
        assert!(!tasklist_lists("notosclient.exe  1 Console  1  1 K\r\n", PC_CLIENT_PROCESS));
        assert!(!tasklist_lists("osrsclient.exe  1 Console  1  1 K\r\n", PC_CLIENT_PROCESS));
    }

    /// `tasklist` still runs, and answers, with no console window of its own.
    #[cfg(windows)]
    #[test]
    fn game_running_asks_tasklist_without_a_window() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
        assert!(LocalFs.game_running().is_ok());
    }

    #[test]
    fn mem_remove_dir_all_removes_the_folder_only() {
        let fs = MemFs::new();
        fs.put("/u/1/a.dat", b"x");
        fs.put("/u/1/sub/b.dat", b"y");
        fs.put("/u/12/a.dat", b"z");
        fs.put("/u/1.dat", b"w");
        fs.remove_dir_all(Path::new("/u/1")).unwrap();
        assert_eq!(fs.paths(), vec!["/u/1.dat", "/u/12/a.dat"]);
        assert!(!fs.is_dir(Path::new("/u/1")).unwrap() && !fs.is_dir(Path::new("/u/1/sub")).unwrap());
        assert!(fs.is_dir(Path::new("/u")).unwrap());
        assert!(fs.remove_dir_all(Path::new("/u/1")).is_err(), "gone");
        fs.fail_writes_under("/u/12");
        assert!(fs.remove_dir_all(Path::new("/u/12")).is_err());
        assert_eq!(fs.get("/u/12/a.dat").unwrap(), b"z");
    }

    #[test]
    fn local_remove_dir_all() {
        let dir = std::env::temp_dir().join(format!("osrs-sync-fs-rm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("1").join("sub")).unwrap();
        std::fs::write(dir.join("1").join("sub").join("a"), b"1").unwrap();
        std::fs::write(dir.join("keep"), b"2").unwrap();
        LocalFs.remove_dir_all(&dir.join("1")).unwrap();
        assert!(!dir.join("1").exists());
        assert!(dir.join("keep").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("osrs-sync-fs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A write that stops partway leaves the old file whole, and no temporary file.
    #[test]
    fn local_interrupted_write_leaves_the_old_file() {
        use std::io::Write;
        let dir = scratch("atomic");
        let f = dir.join("preferences2.dat");
        std::fs::write(&f, b"old bytes").unwrap();
        let r = write_atomic(&f, |out| {
            out.write_all(b"ne")?;
            Err(io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"old bytes");
        assert!(!tmp_path(&f).exists(), "the temporary file is cleaned up");
        // A temporary file left by a crash is replaced on the next write, and goes.
        std::fs::write(tmp_path(&f), b"stale").unwrap();
        LocalFs.write(&f, b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        assert!(!tmp_path(&f).exists());
        assert_eq!(tmp_path(&f).file_name().unwrap(), "preferences2.dat.osrs-tmp");
        // A new file is written the same way.
        LocalFs.write(&dir.join("new.dat"), b"x").unwrap();
        assert_eq!(std::fs::read(dir.join("new.dat")).unwrap(), b"x");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A symlink in place of a file is not followed: reading, writing and `info` refuse it,
    /// and its target is left alone. Unix only: Windows needs a privilege (Developer Mode)
    /// to make a symlink at all.
    #[cfg(unix)]
    #[test]
    fn local_refuses_a_symlink() {
        let dir = scratch("link");
        let target = dir.join("elsewhere.txt");
        std::fs::write(&target, b"not ours").unwrap();
        let link = dir.join("preferences2.dat");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(LocalFs.write(&link, b"new").is_err());
        assert!(LocalFs.read(&link).is_err());
        assert!(LocalFs.info(&link).is_err(), "neither missing nor the target's");
        assert_eq!(std::fs::read(&target).unwrap(), b"not ours");
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link stays");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn local_list_dir_names() {
        let dir = std::env::temp_dir().join(format!("osrs-sync-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("123")).unwrap();
        std::fs::write(dir.join("a"), b"1").unwrap();
        let mut names = LocalFs.list_dir(&dir).unwrap();
        names.sort();
        assert_eq!(names, vec!["123", "a"]);
        assert!(LocalFs.list_dir(&dir.join("nope")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
