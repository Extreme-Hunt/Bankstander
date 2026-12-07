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
    /// `None` means the file is missing.
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>>;
    fn is_dir(&self, p: &Path) -> bool;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// `Some(warning)` carries a non-fatal warning.
    fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>>;
    fn game_running(&self) -> io::Result<bool>;
    /// Force-stops the game (Android: every profile). Not every side can.
    fn stop_game(&self) -> io::Result<()>;
    /// The names in directory `p` (files and folders, no `.`/`..`), in no set order.
    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>>;
    /// Removes folder `p` and everything in it. Only `ops::delete_account` calls this,
    /// after checking that `p` is exactly an account's `users/<id>` folder or its
    /// `current/<key>` copy folder.
    fn remove_dir_all(&self, p: &Path) -> io::Result<()>;
    /// Whether the root access this `Fs` needs works: `su` runs and is allowed. Plain file
    /// access needs none (`true`). Root access asks once and remembers the answer.
    fn root_ok(&self) -> bool {
        true
    }
    /// Forgets a remembered root check, so the next [`Fs::root_ok`] asks again
    /// ("Check again").
    fn recheck_root(&self) {}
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
    fn is_dir(&self, p: &Path) -> bool {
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
    fn root_ok(&self) -> bool {
        (**self).root_ok()
    }
    fn recheck_root(&self) {
        (**self).recheck_root()
    }
}

/// The official PC client's process. Verified on the user's PC (2026-12-03): the Jagex
/// Launcher runs `C:\Program Files (x86)\Jagex Launcher\Games\Old School
/// RuneScape\Client\osclient.exe`.
pub const PC_CLIENT_PROCESS: &str = "osclient.exe";

/// Whether `tasklist /NH` output lists a process named `process` (case-insensitive):
/// a line whose first column is that image name. "INFO: No tasks are running…" lists none.
pub fn tasklist_lists(out: &str, process: &str) -> bool {
    out.lines().filter_map(|l| l.split_whitespace().next()).any(|image| image.eq_ignore_ascii_case(process))
}

pub struct LocalFs;

impl Fs for LocalFs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(p)
    }
    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        std::fs::write(p, data)
    }
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
        match std::fs::metadata(p) {
            Ok(m) => Ok(Some(FileInfo { size: m.len(), modified: m.modified().ok() })),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn is_dir(&self, p: &Path) -> bool {
        p.is_dir()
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

    #[cfg(windows)]
    fn game_running(&self) -> io::Result<bool> {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {PC_CLIENT_PROCESS}"), "/NH"])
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
        fail_prefixes: Vec<String>,
        /// Reads fail under these (and `info` finds nothing, as a failed `stat` under
        /// `su` does).
        fail_read_prefixes: Vec<String>,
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
        /// Makes `write` and `create_dir_all` fail under `prefix`.
        pub fn fail_writes_under(&self, prefix: &str) {
            self.state.lock().unwrap().fail_prefixes.push(norm(prefix));
        }
        /// Makes `read` fail (not as "not found") under `prefix`, and `info` say missing.
        pub fn fail_reads_under(&self, prefix: &str) {
            self.state.lock().unwrap().fail_read_prefixes.push(norm(prefix));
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
                return Ok(None);
            }
            Ok(st.files.get(&p).map(|d| FileInfo { size: d.len() as u64, modified: None }))
        }
        fn is_dir(&self, p: &Path) -> bool {
            self.state.lock().unwrap().dirs.contains(&pnorm(p))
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
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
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

    #[test]
    fn mem_remove_dir_all_removes_the_folder_only() {
        let fs = MemFs::new();
        fs.put("/u/1/a.dat", b"x");
        fs.put("/u/1/sub/b.dat", b"y");
        fs.put("/u/12/a.dat", b"z");
        fs.put("/u/1.dat", b"w");
        fs.remove_dir_all(Path::new("/u/1")).unwrap();
        assert_eq!(fs.paths(), vec!["/u/1.dat", "/u/12/a.dat"]);
        assert!(!fs.is_dir(Path::new("/u/1")) && !fs.is_dir(Path::new("/u/1/sub")));
        assert!(fs.is_dir(Path::new("/u")));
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
