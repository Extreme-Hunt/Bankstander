// Clippy 1.100 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use std::io;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// What an entry of a folder is. A symlink is `Other`: it is never followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Other,
}

/// One entry of a folder ([`Fs::list_entries`]): its name, what it is, and its size in
/// bytes (a file's; 0 for anything else).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
}

pub trait Fs {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>>;
    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()>;
    /// `None` means the file is missing; a check that fails for any other reason is an
    /// error, never `None`.
    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>>;
    /// [`Fs::info`] of each of `paths`, in order: on the phone one root command for all.
    fn stat_many(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<Option<FileInfo>>> {
        paths.iter().map(|p| self.info(p)).collect()
    }
    /// `Ok(false)` when `p` is missing or is not a folder; a check that fails for any
    /// other reason is an error, never `Ok(false)`.
    fn is_dir(&self, p: &Path) -> io::Result<bool>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// Makes folder `p`, whose folder must exist, only if nothing is there: anything at
    /// `p` (a folder, a file, a link) is `AlreadyExists`, so of two writers only one gets
    /// it. A backup set claims its temporary folder so (`backup::write_set`). An `Fs` that
    /// can't refuses (the default).
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("can't make {}", p.display())))
    }
    /// `Some(warning)` carries a non-fatal warning.
    fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>>;
    fn game_running(&self) -> io::Result<bool>;
    /// Force-stops the game (Android: every profile). Not every side can.
    fn stop_game(&self) -> io::Result<()>;
    /// The names in directory `p` (files and folders, no `.`/`..`), in no set order.
    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>>;
    /// The entries of folder `dir` (no `.`/`..`), in no set order, with what each is and
    /// its size: on the phone one root command for the whole folder. Strict: `NotFound`
    /// only when `dir` is surely missing (told by `info`, never by a failed listing);
    /// `dir` not a folder, a failed listing, or an entry that can't be checked is an
    /// error of another kind, never an entry left out.
    ///
    /// The default builds it from `list_dir`, `info` and `is_dir` (two checks per entry;
    /// it can't tell a symlink, which those refuse or follow).
    fn list_entries(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let names = match self.list_dir(dir) {
            Ok(n) => n,
            Err(e) => {
                return Err(match self.info(dir) {
                    Ok(None) => io::Error::new(io::ErrorKind::NotFound, format!("no folder {}", dir.display())),
                    Ok(Some(_)) if e.kind() == io::ErrorKind::NotFound => not_a_folder(dir),
                    Ok(Some(_)) => e,
                    Err(ie) => ie,
                })
            }
        };
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let p = dir.join(&name);
            let Some(info) = self.info(&p)? else { return Err(vanished(&p)) };
            let (kind, size) = if self.is_dir(&p)? { (EntryKind::Dir, 0) } else { (EntryKind::File, info.size) };
            out.push(Entry { name, kind, size });
        }
        Ok(out)
    }
    /// The entries of folder `dir` ([`Fs::list_entries`]), each with its own entries when
    /// it is a folder (empty for anything else): on the phone one root command for both
    /// levels (an account's backups, one folder per set). Strict like `list_entries`: a
    /// subfolder that can't be listed is an error, never one left out.
    fn list_entries_deep(&self, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
        let mut out = Vec::new();
        for e in self.list_entries(dir)? {
            let kids = if e.kind == EntryKind::Dir { self.list_entries(&dir.join(&e.name))? } else { Vec::new() };
            out.push((e, kids));
        }
        Ok(out)
    }
    /// Marks folder `from` complete ([`SET_COMPLETE`], an empty file in it, made durable)
    /// and renames it to `to`, in the same folder, in one step (on the phone one root
    /// command for both): refused (`AlreadyExists`) when anything is at `to`, an empty
    /// folder included, so nothing is ever replaced. With `origin`, an empty file
    /// `.origin-<origin>` ([`ORIGIN_PREFIX`]; the caller's token, `[A-Za-z0-9_-]` only)
    /// is made in `from` in the same step as the mark, before the rename, never through a
    /// link. Only backup sets call this, moving a set's hidden temporary folder to its
    /// name (`backup::write_set`, `backup::settle_stale_temps`). An `Fs` that can't
    /// refuses (the default).
    fn rename_dir(&self, from: &Path, _to: &Path, _origin: Option<&str>) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("can't rename {}", from.display())))
    }
    /// Removes each of `paths`, an empty folder (never one with anything in it, a file or
    /// a link), in order: on the phone one root command per chunk. Only backups call
    /// this, for a set's folder once its files are deleted (`retention::delete`), for
    /// a set's temporary folder (`backup::write_set`), and for the app's own folders in
    /// an account's backups folder and then that folder (`delete::delete_backups`). An
    /// `Fs` that can't refuses (the default).
    fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
        paths.iter().map(|p| Err(io::Error::new(io::ErrorKind::Unsupported, format!("can't remove {}", p.display())))).collect()
    }
    /// Removes folder `p` and everything in it. Only `delete::delete_account` calls this,
    /// after checking that `p` is exactly an account's `users/<id>` folder or its
    /// `current/<key>` copy folder (its backups folder goes piece by piece, keeping what
    /// is not the app's: `delete::delete_backups`).
    fn remove_dir_all(&self, p: &Path) -> io::Result<()>;
    /// Removes the plain file `p` (never a folder or a link). Only backups call this:
    /// `retention::delete`, after checking that `p` is a game file in a set's folder
    /// directly in an account's `osrs_backups/<key>` folder, `backup::write_set`, for
    /// the files of a set's own temporary folder (one that failed, or a crash left), and
    /// `delete::delete_backups`, for the files in the app's own folders there. An
    /// `Fs` that can't remove files refuses (the default).
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("can't remove {}", p.display())))
    }
    /// [`Fs::remove_file`] of each of `paths`, in order: on the phone one root command for
    /// all (a prune of many old backups).
    fn remove_files(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
        paths.iter().map(|p| self.remove_file(p)).collect()
    }
    /// Whether the root access this `Fs` needs works: `su` runs and is allowed. Plain file
    /// access needs none (`true`). Root access asks once and remembers the answer.
    fn root_ok(&self) -> bool {
        true
    }
    /// Forgets what is remembered of `p` (`CachedFs`), so the next read of it asks the
    /// disk: before a read that a write depends on, when another writer may have changed
    /// the file meanwhile.
    fn forget(&self, _p: &Path) {}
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
    fn stat_many(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<Option<FileInfo>>> {
        (**self).stat_many(paths)
    }
    fn is_dir(&self, p: &Path) -> io::Result<bool> {
        (**self).is_dir(p)
    }
    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        (**self).create_dir_all(p)
    }
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        (**self).create_dir(p)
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
    fn list_entries(&self, p: &Path) -> io::Result<Vec<Entry>> {
        (**self).list_entries(p)
    }
    fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        (**self).remove_dir_all(p)
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        (**self).remove_file(p)
    }
    fn remove_files(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
        (**self).remove_files(paths)
    }
    fn list_entries_deep(&self, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
        (**self).list_entries_deep(dir)
    }
    fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
        (**self).rename_dir(from, to, origin)
    }
    fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
        (**self).remove_empty_dirs(paths)
    }
    fn root_ok(&self) -> bool {
        (**self).root_ok()
    }
    fn forget(&self, p: &Path) {
        (**self).forget(p)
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
/// RuneScape\Client\osclient.exe`. Under Wine (Linux) it keeps that name.
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub const PC_CLIENT_PROCESS: &str = "osclient.exe";

/// `CREATE_NO_WINDOW`: the release app has no console, so without this flag Windows
/// would open one for `tasklist` and flash it on screen.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether `tasklist /NH` output lists a process named `process` (case-insensitive):
/// a line whose first column is that image name. "INFO: No tasks are running…" lists none.
#[cfg(any(windows, test))]
pub fn tasklist_lists(out: &str, process: &str) -> bool {
    out.lines().filter_map(|l| l.split_whitespace().next()).any(|image| image.eq_ignore_ascii_case(process))
}

/// Whether a process in `proc` (Linux's `/proc`) is the PC client: its name or program
/// is [`PC_CLIENT_PROCESS`]. Errors when `proc` can't be listed, or when it shows no
/// process but this app's own (a sandbox's PID namespace: the game can't be seen there).
#[cfg(any(target_os = "linux", test))]
fn proc_running(proc: &Path) -> io::Result<bool> {
    let is_client = |name: &str| {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        base.trim().eq_ignore_ascii_case(PC_CLIENT_PROCESS)
    };
    let own = std::process::id().to_string();
    let mut others = 0usize;
    for e in std::fs::read_dir(proc)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if name != own {
            others += 1;
        }
        // A process that ended meanwhile, or one not ours to read, is passed over.
        if std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| is_client(&c)) {
            return Ok(true);
        }
        let cmdline = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        // The program, or the one a Wine loader runs (`wine64-preloader [wine64] <exe>`).
        let args: Vec<String> = cmdline.split(|b| *b == 0).take(3).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        if args.iter().any(|a| is_client(a)) {
            return Ok(true);
        }
    }
    if others == 0 {
        return Err(io::Error::other("only this app's own process shows in /proc (a sandbox?), so whether the game runs can't be told"));
    }
    Ok(false)
}

/// Why this app runs in a sandbox that can't see the game, if it does: a Flatpak
/// (`<root>/.flatpak-info`), or bwrap as PID 1 of its own PID namespace
/// (`<proc>/1/comm`). `$container` alone is not one: toolbox, distrobox and podman set it
/// but share the host's processes, so `/proc` sees the game there.
#[cfg(any(target_os = "linux", test))]
fn sandbox(root: &Path, proc: &Path) -> Option<&'static str> {
    if root.join(".flatpak-info").exists() {
        return Some("a Flatpak");
    }
    let init = std::fs::read_to_string(proc.join("1").join("comm")).unwrap_or_default();
    (init.trim() == "bwrap").then_some("a bwrap sandbox")
}

/// Whether `ps` (macOS) lists the PC client: `comm` is the output of `ps -axo pid=,comm=`
/// (each process's program), `args` that of `ps -axo pid=,args=` (its arguments). A
/// process counts by its program's name, or, for a Wine loader (a Windows client under
/// Wine, CrossOver or Whisky), by the name of the program it runs, its first argument:
/// never by any other argument (a path into the client's folder, say). This app's own
/// process (`own`) and a line without a pid never count.
#[cfg(any(target_os = "macos", test))]
fn ps_lists_client(comm: &str, args: &str, own: u32) -> bool {
    const NAMES: [&str; 4] = [PC_CLIENT_PROCESS, "osclient", "Old School RuneScape", "Old School RuneScape.exe"];
    let base = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).trim().to_string();
    let named = |p: &str| NAMES.iter().any(|n| base(p).eq_ignore_ascii_case(n));
    // A line's pid and the rest, when the pid is another process's.
    let other = |line: &str| -> Option<String> {
        let line = line.trim_start();
        let (pid, rest) = line.split_once(char::is_whitespace)?;
        let pid: u32 = pid.parse().ok()?;
        (pid != own).then(|| rest.trim().to_string())
    };
    if comm.lines().filter_map(other).any(|program| named(&program)) {
        return true;
    }
    args.lines().filter_map(other).any(|line| {
        // The loader's path has no blanks (wine, wine64, wine64-preloader, wineloader);
        // the program it runs may (`C:\Program Files (x86)\…\osclient.exe --x`), so
        // it runs to its `.exe`, or else to the first blank.
        let Some((loader, rest)) = line.split_once(char::is_whitespace) else { return false };
        if !base(loader).to_ascii_lowercase().starts_with("wine") {
            return false;
        }
        let rest = rest.trim_start();
        let program = match rest.to_ascii_lowercase().find(".exe") {
            Some(i) => &rest[..i + 4],
            None => rest.split_whitespace().next().unwrap_or(""),
        };
        named(program)
    })
}

/// The system's own `tasklist.exe`, `<SystemRoot>\System32\tasklist.exe`. A bare
/// `tasklist` would be looked up in the app's folder first, so a planted `tasklist.exe`
/// there would run instead. Without a `SystemRoot` it is an error, which callers treat as
/// "the game is running" (the safe answer). `system_root` is the value of that variable.
#[cfg(any(windows, test))]
fn tasklist_path(system_root: Option<std::ffi::OsString>) -> io::Result<std::path::PathBuf> {
    match system_root {
        Some(root) if !root.is_empty() => Ok(Path::new(&root).join("System32").join("tasklist.exe")),
        _ => Err(io::Error::other("SystemRoot is not set, so tasklist can't be found")),
    }
}

/// The empty file [`Fs::rename_dir`] puts in a backup set's temporary folder just before
/// renaming it, in the same step: a leftover temporary folder holding it was a whole set
/// (`backup::settle_stale_temps` finishes it), one without was interrupted (removed).
/// It is no file of the set: listings, restores, sizes and the dedupe ignore it.
pub const SET_COMPLETE: &str = ".complete";

/// What the empty file [`Fs::rename_dir`] puts beside [`SET_COMPLETE`], in the same step,
/// to record what made a backup set starts with: `.origin-<token>`
/// (`backup::Origin::token`). Like the mark, it is no file of the set.
pub const ORIGIN_PREFIX: &str = ".origin-";

/// What a file being written is called until it is complete: `<name>.osrs-tmp` in the same
/// folder, renamed over `<name>` at the end. No listing the app reads matches it (account
/// folders are digits, copies and backups have fixed names, backup sets parsed folder
/// names), and the next write to the same file replaces one left by a crash. A backup set
/// is written in a hidden folder `.<set name>.osrs-tmp` (see `backup`).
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

/// Runs `step` up to `tries` times, `pause` apart, while it is refused
/// (`PermissionDenied`); any other result is returned at once.
fn retry_denied<T>(tries: usize, pause: std::time::Duration, mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut left = tries.max(1);
    loop {
        match step() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && left > 1 => {
                left -= 1;
                std::thread::sleep(pause);
            }
            r => return r,
        }
    }
}

fn not_a_folder(p: &Path) -> io::Error {
    io::Error::other(format!("{} is not a folder", p.display()))
}

/// An entry listed but gone when checked: an error, so it is never silently left out.
fn vanished(p: &Path) -> io::Error {
    io::Error::other(format!("{} changed while it was listed", p.display()))
}

fn symlink_refused(p: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("refusing to follow a symlink: {}", p.display()))
}

/// Writes `bytes` to the local file `path` whole, as [`LocalFs`]'s writes do (see
/// [`write_atomic_with`]), making its folder first. For the app's own files: drafts,
/// settings, caches.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic_with(path, |f| f.write_all(bytes))
}

#[cfg(test)]
thread_local! {
    /// How many times this thread's writes reached [`sync_folder_of`].
    static FOLDER_SYNCS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Makes the rename of `path` durable: on Unix (Android included) its folder is synced,
/// which is what commits a rename (ext4, f2fs: else a power loss can bring the old file
/// back). The file is in place by then, so a failed folder sync is only logged.
///
/// Windows has nothing to do here: it has no documented folder sync (`FlushFileBuffers`
/// is documented for files, and for a whole volume with admin rights;
/// `MOVEFILE_WRITE_THROUGH` only covers a move across volumes). NTFS journals the rename
/// itself, so after a power loss the file is the old one or the new one, never a part;
/// only the last seconds' rename can be lost, and the `.osrs-tmp` it leaves is replaced
/// by the next write.
#[cfg_attr(not(unix), allow(unused_variables))]
fn sync_folder_of(path: &Path) {
    #[cfg(test)]
    FOLDER_SYNCS.with(|c| c.set(c.get() + 1));
    #[cfg(unix)]
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if let Err(e) = std::fs::File::open(dir).and_then(|d| d.sync_all()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            log::warn!("{}", crate::report::log_safe(&format!("{name} written, but its folder could not be synced: {e}")));
        }
    }
}

/// Writes `p` so that it is either the old file or the whole new one, never a part: `fill`
/// writes a fresh [`tmp_path`], which is synced to disk and then renamed over `p` (on
/// Windows too), and the rename is made durable ([`sync_folder_of`]). On any failure the
/// temporary file is removed and `p` is untouched.
fn write_atomic_with(p: &Path, fill: impl FnOnce(&mut std::fs::File) -> io::Result<()>) -> io::Result<()> {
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
    match result {
        Ok(()) => sync_folder_of(p),
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
        }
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
        write_atomic_with(p, |f| f.write_all(data))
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
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir(p)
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
    fn list_entries(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            // A name that isn't UTF-8 can't be an account id or one of our files.
            let Ok(name) = e.file_name().into_string() else { continue };
            let m = match std::fs::symlink_metadata(e.path()) {
                Ok(m) => m,
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(vanished(&e.path())),
                Err(err) => return Err(err),
            };
            let t = m.file_type();
            let (kind, size) = if t.is_symlink() {
                (EntryKind::Other, 0)
            } else if t.is_dir() {
                (EntryKind::Dir, 0)
            } else if t.is_file() {
                (EntryKind::File, m.len())
            } else {
                (EntryKind::Other, 0)
            };
            out.push(Entry { name, kind, size });
        }
        Ok(out)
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
    /// Refused when anything is at `to` (checked first: a rename over an empty folder
    /// would replace it on Unix). The rename is made durable as a write's is. On Windows
    /// a rename refused for a moment (a virus scanner or the indexer holding a file just
    /// written in it) is tried again for up to about a second.
    fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
        not_a_symlink(from)?;
        if std::fs::symlink_metadata(to).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} already exists", to.display())));
        }
        if !std::fs::symlink_metadata(from)?.is_dir() {
            return Err(not_a_folder(from));
        }
        // The origin first: the completion mark vouches for everything in the set.
        let marks: Vec<std::path::PathBuf> = origin.map(|o| format!("{ORIGIN_PREFIX}{o}")).into_iter().chain([SET_COMPLETE.to_string()]).map(|n| from.join(n)).collect();
        for mark in &marks {
            not_a_symlink(mark)?;
        }
        for mark in &marks {
            std::fs::File::create(mark)?.sync_all()?;
        }
        sync_folder_of(&marks[0]);
        let tries = if cfg!(windows) { 8 } else { 1 };
        retry_denied(tries, std::time::Duration::from_millis(125), || std::fs::rename(from, to))?;
        sync_folder_of(to);
        Ok(())
    }
    fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
        paths
            .iter()
            .map(|p| match std::fs::symlink_metadata(p) {
                // `remove_dir` removes only an empty folder.
                Ok(m) if m.is_dir() => std::fs::remove_dir(p),
                Ok(_) => Err(not_a_folder(p)),
                Err(e) => Err(e),
            })
            .collect()
    }

    #[cfg(windows)]
    fn game_running(&self) -> io::Result<bool> {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new(tasklist_path(std::env::var_os("SystemRoot"))?)
            .args(["/FI", &format!("IMAGENAME eq {PC_CLIENT_PROCESS}"), "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        if !out.status.success() {
            // Callers treat an error as "running", the safe answer.
            return Err(io::Error::other(format!("tasklist failed ({})", out.status)));
        }
        Ok(tasklist_lists(&String::from_utf8_lossy(&out.stdout), PC_CLIENT_PROCESS))
    }
    /// Linux: the client runs under Wine; `/proc` names it (see [`proc_running`]).
    #[cfg(target_os = "linux")]
    fn game_running(&self) -> io::Result<bool> {
        // A sandbox sees only its own processes: can't tell, so nothing is written.
        if let Some(what) = sandbox(Path::new("/"), Path::new("/proc")) {
            return Err(io::Error::other(format!("the app runs in {what}, which can't see the game")));
        }
        proc_running(Path::new("/proc"))
    }
    /// macOS: `/bin/ps` (by its full path, as `tasklist` is) lists the programs running
    /// and their arguments (a Windows client under Wine, CrossOver or Whisky shows there):
    /// see [`ps_lists_client`].
    #[cfg(target_os = "macos")]
    fn game_running(&self) -> io::Result<bool> {
        let ps = |fields: &str| -> io::Result<String> {
            let out = std::process::Command::new("/bin/ps").args(["-axo", fields]).output()?;
            if !out.status.success() {
                // Callers can't tell then: nothing is written to the game.
                return Err(io::Error::other(format!("ps failed ({})", out.status)));
            }
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        Ok(ps_lists_client(&ps("pid=,comm=")?, &ps("pid=,args=")?, std::process::id()))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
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
        /// `game_running` fails with this (see `MemFs::set_running_unknown`).
        running_unknown: Option<String>,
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
        /// The game starts once this many more writes went through (see
        /// `MemFs::set_running_after_writes`).
        running_after_writes: Option<usize>,
        /// Folders under these stay when removed, although the removal says it worked
        /// (see `MemFs::keep_dirs_on_remove`).
        keep_on_remove: Vec<String>,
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
        /// Makes `game_running` fail with `why` (it can't tell), or answer again (`None`).
        pub fn set_running_unknown(&self, why: Option<&str>) {
            self.state.lock().unwrap().running_unknown = why.map(str::to_string);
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
        /// Ends what [`MemFs::fail_writes_under`] and [`MemFs::fail_reads_under`] started.
        pub fn clear_failures(&self) {
            let mut st = self.state.lock().unwrap();
            st.fail_prefixes.clear();
            st.fail_read_prefixes.clear();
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
        /// Makes the game start (`game_running` says yes) once `n` more writes went
        /// through: the user starts it during a run.
        pub fn set_running_after_writes(&self, n: usize) {
            self.state.lock().unwrap().running_after_writes = Some(n);
        }
        /// Makes `remove_dir_all` of a folder under `prefix` say it worked and leave
        /// everything there (something made it again at once).
        pub fn keep_dirs_on_remove(&self, prefix: &str) {
            self.state.lock().unwrap().keep_on_remove.push(norm(prefix));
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
            if let Some(n) = st.running_after_writes {
                let n = n.saturating_sub(1);
                st.running_after_writes = (n > 0).then_some(n);
                st.running |= n == 0;
            }
            Ok(())
        }
        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            let p = pnorm(p);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: stat blocked"));
            }
            // A folder is there too, as `stat` says (size 0 here).
            let modified = st.modified.get(&p).copied();
            let folder = st.dirs.contains(&p).then_some(FileInfo { size: 0, modified });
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
        fn create_dir(&self, p: &Path) -> io::Result<()> {
            let p = pnorm(p);
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &p) {
                return Err(denied());
            }
            if st.dirs.contains(&p) || st.files.contains_key(&p) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("MemFs: {p} exists")));
            }
            if !parent(&p).is_some_and(|d| st.dirs.contains(d)) {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            st.dirs.insert(p);
            Ok(())
        }
        fn fix_app_perms(&self, _p: &Path) -> io::Result<Option<String>> {
            Ok(None)
        }
        fn game_running(&self) -> io::Result<bool> {
            let st = self.state.lock().unwrap();
            match &st.running_unknown {
                Some(why) => Err(io::Error::other(why.clone())),
                None => Ok(st.running),
            }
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
        fn list_entries(&self, dir: &Path) -> io::Result<Vec<Entry>> {
            let p = pnorm(dir);
            let st = self.state.lock().unwrap();
            if under(&st.fail_read_prefixes, &p) {
                return Err(io::Error::other("MemFs: listing blocked"));
            }
            if !st.dirs.contains(&p) {
                if st.files.contains_key(&p) {
                    return Err(not_a_folder(dir));
                }
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            let mut out = Vec::new();
            let children = st.dirs.iter().map(|c| (c, None)).chain(st.files.iter().map(|(c, d)| (c, Some(d.len() as u64))));
            for (c, size) in children.filter(|(c, _)| parent(c) == Some(p.as_str())) {
                if under(&st.fail_read_prefixes, c) {
                    return Err(io::Error::other("MemFs: stat blocked"));
                }
                let name = c.rsplit('/').next().unwrap_or_default().to_string();
                out.push(match size {
                    None => Entry { name, kind: EntryKind::Dir, size: 0 },
                    Some(size) => Entry { name, kind: EntryKind::File, size },
                });
            }
            Ok(out)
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
            if under(&st.keep_on_remove, &p) {
                return Ok(());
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
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
            let (from, to) = (pnorm(from), pnorm(to));
            let mut st = self.state.lock().unwrap();
            if blocked(&st, &from) || blocked(&st, &to) {
                return Err(denied());
            }
            if st.dirs.contains(&to) || st.files.contains_key(&to) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("MemFs: {to} exists")));
            }
            if !st.dirs.contains(&from) {
                return Err(io::Error::from(io::ErrorKind::NotFound));
            }
            st.files.insert(format!("{from}/{SET_COMPLETE}"), Vec::new());
            if let Some(o) = origin {
                st.files.insert(format!("{from}/{ORIGIN_PREFIX}{o}"), Vec::new());
            }
            let moved = |c: &str| under(std::slice::from_ref(&from), c).then(|| format!("{to}{}", &c[from.len()..]));
            let dirs: Vec<String> = st.dirs.iter().map(|d| moved(d).unwrap_or_else(|| d.clone())).collect();
            st.dirs = dirs.into_iter().collect();
            let files = std::mem::take(&mut st.files);
            st.files = files.into_iter().map(|(c, d)| (moved(&c).unwrap_or(c), d)).collect();
            let times = std::mem::take(&mut st.modified);
            st.modified = times.into_iter().map(|(c, t)| (moved(&c).unwrap_or(c), t)).collect();
            Ok(())
        }
        fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
            let mut st = self.state.lock().unwrap();
            paths
                .iter()
                .map(|p| {
                    let p = pnorm(p);
                    if blocked(&st, &p) {
                        return Err(denied());
                    }
                    if !st.dirs.contains(&p) {
                        return Err(io::Error::from(if st.files.contains_key(&p) { io::ErrorKind::InvalidInput } else { io::ErrorKind::NotFound }));
                    }
                    if st.dirs.iter().chain(st.files.keys()).any(|c| parent(c) == Some(p.as_str())) {
                        return Err(io::Error::other("MemFs: folder not empty"));
                    }
                    st.dirs.remove(&p);
                    Ok(())
                })
                .collect()
        }
    }
}

/// An `Fs` that counts the calls made through it, by method: on the phone each call
/// (but `root_ok`, `recheck_root` and `root_note`, which are remembered) is one root
/// command, so a listing's cost is pinned by counting.
#[cfg(any(test, feature = "testing"))]
pub mod counting {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    pub struct Counting<F> {
        pub inner: F,
        calls: Mutex<BTreeMap<&'static str, usize>>,
    }

    impl<F: Fs> Counting<F> {
        pub fn new(inner: F) -> Counting<F> {
            Counting { inner, calls: Mutex::new(BTreeMap::new()) }
        }
        fn count(&self, what: &'static str) {
            *self.calls.lock().unwrap().entry(what).or_default() += 1;
        }
        /// The calls of method `what` so far.
        pub fn of(&self, what: &str) -> usize {
            self.calls.lock().unwrap().get(what).copied().unwrap_or(0)
        }
        /// Every call so far, by method.
        pub fn calls(&self) -> BTreeMap<&'static str, usize> {
            self.calls.lock().unwrap().clone()
        }
        /// How many calls so far, of every method.
        pub fn total(&self) -> usize {
            self.calls.lock().unwrap().values().sum()
        }
        pub fn reset(&self) {
            self.calls.lock().unwrap().clear();
        }
    }

    impl<F: Fs> Fs for Counting<F> {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.count("read");
            self.inner.read(p)
        }
        fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
            self.count("write");
            self.inner.write(p, data)
        }
        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            self.count("info");
            self.inner.info(p)
        }
        /// One call (one root command on the phone), however many paths.
        fn stat_many(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<Option<FileInfo>>> {
            self.count("stat_many");
            paths.iter().map(|p| self.inner.info(p)).collect()
        }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            self.count("is_dir");
            self.inner.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            self.count("create_dir_all");
            self.inner.create_dir_all(p)
        }
        fn create_dir(&self, p: &Path) -> io::Result<()> {
            self.count("create_dir");
            self.inner.create_dir(p)
        }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
            self.count("fix_app_perms");
            self.inner.fix_app_perms(p)
        }
        fn game_running(&self) -> io::Result<bool> {
            self.count("game_running");
            self.inner.game_running()
        }
        fn stop_game(&self) -> io::Result<()> {
            self.count("stop_game");
            self.inner.stop_game()
        }
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            self.count("list_dir");
            self.inner.list_dir(p)
        }
        fn list_entries(&self, p: &Path) -> io::Result<Vec<Entry>> {
            self.count("list_entries");
            self.inner.list_entries(p)
        }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            self.count("remove_dir_all");
            self.inner.remove_dir_all(p)
        }
        fn remove_file(&self, p: &Path) -> io::Result<()> {
            self.count("remove_file");
            self.inner.remove_file(p)
        }
        /// One call (one root command on the phone), however many paths; none for none
        /// (the phone sends no command then).
        fn remove_files(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
            if !paths.is_empty() {
                self.count("remove_files");
            }
            paths.iter().map(|p| self.inner.remove_file(p)).collect()
        }
        /// One call (one root command on the phone), both levels.
        fn list_entries_deep(&self, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
            self.count("list_entries_deep");
            self.inner.list_entries_deep(dir)
        }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
            self.count("rename_dir");
            self.inner.rename_dir(from, to, origin)
        }
        /// One call (one root command on the phone), however many paths; none for none.
        fn remove_empty_dirs(&self, paths: &[std::path::PathBuf]) -> Vec<io::Result<()>> {
            if !paths.is_empty() {
                self.count("remove_empty_dirs");
            }
            self.inner.remove_empty_dirs(paths)
        }
        fn root_ok(&self) -> bool {
            self.inner.root_ok()
        }
        fn recheck_root(&self) {
            self.inner.recheck_root()
        }
        fn root_note(&self) -> Option<String> {
            self.inner.root_note()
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

    /// Linux: the client runs under Wine (Proton, Lutris, Bolt): a process in `/proc`
    /// whose name or program is `osclient.exe`, however its path is spelled.
    #[test]
    fn proc_finds_the_pc_client_under_wine() {
        let dir = std::env::temp_dir().join(format!("osrs-sync-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proc = |pid: &str, comm: &str, cmdline: &[u8]| {
            std::fs::create_dir_all(dir.join(pid)).unwrap();
            std::fs::write(dir.join(pid).join("comm"), comm).unwrap();
            std::fs::write(dir.join(pid).join("cmdline"), cmdline).unwrap();
        };
        proc("1", "systemd\n", b"/sbin/init\0");
        proc("200", "bash\n", b"bash\0-c\0echo osclient.exe\0");
        std::fs::create_dir_all(dir.join("self")).unwrap();
        std::fs::write(dir.join("version"), "x").unwrap();
        assert!(!proc_running(&dir).unwrap(), "only a mention in a later argument");
        proc("300", "wine-preloader\n", b"C:\\users\\steamuser\\Jagex\\osclient.exe\0--x\0");
        assert!(proc_running(&dir).unwrap(), "by program path");
        std::fs::remove_dir_all(dir.join("300")).unwrap();
        proc("301", "OSClient.exe\n", b"");
        assert!(proc_running(&dir).unwrap(), "by name, case-insensitive");
        std::fs::remove_dir_all(dir.join("301")).unwrap();
        proc("302", "wine64-preload\n", b"/usr/bin/wine64-preloader\0Z:\\home\\me\\osclient.exe\0");
        assert!(proc_running(&dir).unwrap(), "the program after the Wine loader");
        // The loader before Wine renames itself: the program is the third argument.
        proc("303", "wine64-preload\n", b"wine64-preloader\0wine64\0C:\\Jagex\\osclient.exe\0");
        assert!(proc_running(&dir).unwrap(), "the program after wine64-preloader wine64");
        std::fs::remove_dir_all(dir.join("303")).unwrap();
        // No /proc: an error, which callers take as "running".
        assert!(proc_running(&dir.join("missing")).is_err());
        // Only this app's own process to be seen (a sandbox's own PID namespace): the game
        // can't be checked, so an error too.
        let alone = dir.join("alone");
        std::fs::create_dir_all(alone.join(std::process::id().to_string())).unwrap();
        std::fs::create_dir_all(alone.join("self")).unwrap();
        assert!(proc_running(&alone).is_err(), "only our own pid");
        std::fs::remove_dir_all(alone.join(std::process::id().to_string())).unwrap();
        assert!(proc_running(&alone).is_err(), "no process at all");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Re-review New 2: a Flatpak sandbox (`/.flatpak-info`, `$container`, or bwrap as
    /// PID 1 of its own PID namespace) can't see the game: the check says so.
    #[test]
    fn a_sandbox_is_told() {
        let dir = std::env::temp_dir().join(format!("osrs-sync-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (root, proc) = (dir.join("root"), dir.join("proc"));
        std::fs::create_dir_all(proc.join("1")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(proc.join("1").join("comm"), "systemd\n").unwrap();
        // A plain system, or toolbox, distrobox and podman, which set $container but share
        // the host's processes, so /proc sees the game there: no sandbox ($container is
        // not read at all, I-2).
        assert!(sandbox(&root, &proc).is_none(), "a plain system");
        std::fs::write(proc.join("1").join("comm"), "bwrap\n").unwrap();
        assert!(sandbox(&root, &proc).is_some(), "bwrap as PID 1");
        std::fs::write(proc.join("1").join("comm"), "systemd\n").unwrap();
        std::fs::write(root.join(".flatpak-info"), "[Application]\n").unwrap();
        assert!(sandbox(&root, &proc).is_some(), "/.flatpak-info");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// macOS: `ps -axo pid=,comm=` lists each process's program, `ps -axo pid=,args=` its
    /// arguments; the client's name there is not confirmed, so the Windows name and the
    /// app's name both count. Only the program counts (or the one a Wine loader runs),
    /// never an argument naming the client's folder, and never this app's own process.
    #[test]
    fn ps_finds_the_pc_client() {
        let own = 4242;
        let found = |comm: &str, args: &str| ps_lists_client(comm, args, own);
        assert!(found("  1 /sbin/launchd\n 77 /Applications/Old School RuneScape.app/Contents/MacOS/osclient\n", ""));
        assert!(found(" 77 /Applications/Old School RuneScape.app/Contents/MacOS/Old School RuneScape\n", ""));
        assert!(found("77 /x/OSCLIENT.EXE\n", ""));
        // A Windows client under Wine, CrossOver or Whisky is seen by its arguments.
        assert!(found("90 /usr/local/bin/wine64-preloader\n", "90 /usr/local/bin/wine64-preloader C:\\Program Files (x86)\\Jagex\\osclient.exe --x\n"));
        assert!(found("", "90 wine64-preloader Z:\\Users\\me\\osclient.exe\n"));
        assert!(found("", "90 /opt/wine/bin/wine Z:\\Users\\me\\Old School RuneScape\\osclient.exe\n"));
        // Mentions are not the program.
        assert!(!found("12 /usr/bin/grep\n", "12 grep osclient.exe\n"), "only a mention");
        assert!(!found("  1 /sbin/launchd\n 5 /usr/bin/osclient-helper\n 6 /bin/zsh\n", ""));
        let folder = "/Users/me/Library/Application Support/Jagex/Old School Runescape/users/123";
        assert!(!found("50 /usr/local/bin/code\n", &format!("50 /usr/local/bin/code {folder}\n")), "a path into the client's folder");
        assert!(!found("", &format!("51 /usr/local/bin/wine64-preloader C:\\x\\notepad.exe {folder}/osclient.exe\n")), "an argument of another Windows program");
        // This app itself, started with the client's folder, or named like it.
        assert!(!found(&format!("{own} /Applications/bankstander.app/Contents/MacOS/bankstander\n"), &format!("{own} bankstander {folder}\n")));
        assert!(!found(&format!("{own} /x/osclient\n"), ""), "this app's own process");
        assert!(!found("", ""));
        assert!(!found("not a pid osclient\n", ""), "a line without a pid");
    }

    #[test]
    fn tasklist_is_the_system_one() {
        let p = tasklist_path(Some(r"C:\Windows".into())).unwrap();
        assert_eq!(p, Path::new(r"C:\Windows").join("System32").join("tasklist.exe"));
        assert!(p.ends_with("System32/tasklist.exe"));
    }

    /// No `SystemRoot` is an error (callers read it as "running"), never a bare `tasklist`.
    #[test]
    fn tasklist_without_a_system_root_is_an_error() {
        assert!(tasklist_path(None).is_err());
        assert!(tasklist_path(Some("".into())).is_err());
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

    /// The app's own files: their folder is made, the file written whole, and no
    /// temporary file is left, a stale one included.
    #[test]
    fn write_atomic_makes_the_folder_and_leaves_no_temp() {
        let dir = scratch("own");
        let f = dir.join("drafts").join("0123456789abcdef.bin");
        write_atomic(&f, b"one").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"one");
        std::fs::write(tmp_path(&f), b"stale").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        let names: Vec<_> = std::fs::read_dir(f.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["0123456789abcdef.bin"], "no temporary file is left");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every local write makes its rename durable (SC-6): `LocalFs::write` (backups,
    /// `current/`, game files) as well as `write_atomic` (the app's own files) syncs the
    /// file's folder once the rename is done, and a failed write never gets that far.
    /// Only the call is counted here; on Windows it does nothing (see `sync_folder_of`).
    #[test]
    fn local_writes_sync_their_folder_after_the_rename() {
        let dir = scratch("dirsync");
        let f = dir.join("entryswaps.dat");
        let synced = || FOLDER_SYNCS.with(|c| c.get());
        let before = synced();
        LocalFs.write(&f, b"one").unwrap();
        assert_eq!(synced() - before, 1, "LocalFs::write");
        write_atomic(&f, b"two").unwrap();
        assert_eq!(synced() - before, 2, "write_atomic");
        assert!(write_atomic_with(&f, |_| Err(io::Error::other("disk full"))).is_err());
        assert_eq!(synced() - before, 2, "not after a failed write");
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A write that stops partway leaves the old file whole, and no temporary file.
    #[test]
    fn local_interrupted_write_leaves_the_old_file() {
        use std::io::Write;
        let dir = scratch("atomic");
        let f = dir.join("preferences2.dat");
        std::fs::write(&f, b"old bytes").unwrap();
        let r = write_atomic_with(&f, |out| {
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

    /// Renaming onto a read-only file fails on Windows: the error comes back, the old file
    /// is whole, and no temporary file is left.
    #[cfg(windows)]
    #[test]
    fn write_atomic_onto_a_read_only_file_fails_cleanly() {
        let dir = scratch("readonly");
        let f = dir.join("preferences2.dat");
        std::fs::write(&f, b"old bytes").unwrap();
        let mut perms = std::fs::metadata(&f).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&f, perms).unwrap();
        /// Makes the file writable and removes the scratch folder, even when an assert
        /// fails (a read-only file would stay behind).
        struct Cleanup(std::path::PathBuf, std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Ok(m) = std::fs::metadata(&self.1) {
                    let mut perms = m.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&self.1, perms);
                }
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone(), f.clone());
        for r in [write_atomic(&f, b"new"), LocalFs.write(&f, b"new")] {
            assert!(r.is_err(), "the read-only file is not replaced");
            assert_eq!(std::fs::read(&f).unwrap(), b"old bytes");
            assert!(!tmp_path(&f).exists(), "the temporary file is cleaned up");
        }
    }

    /// Renaming onto a file another program holds open (without share-delete, as a game
    /// writing it would) fails on Windows: same guarantees.
    #[cfg(windows)]
    #[test]
    fn write_atomic_onto_a_held_open_file_fails_cleanly() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("held");
        let f = dir.join("preferences2.dat");
        std::fs::write(&f, b"old bytes").unwrap();
        // share_mode 3 = read and write sharing, but not delete (so not rename over it).
        let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(&f).unwrap();
        let r = write_atomic(&f, b"new");
        assert!(r.is_err(), "a file held open is not replaced");
        assert!(!tmp_path(&f).exists(), "the temporary file is cleaned up");
        drop(held);
        assert_eq!(std::fs::read(&f).unwrap(), b"old bytes");
        write_atomic(&f, b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new", "once released, the write goes through");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A destination that is a folder cannot be replaced by a file, on any OS.
    #[test]
    fn write_atomic_onto_a_folder_fails_cleanly() {
        let dir = scratch("folder");
        let f = dir.join("preferences2.dat");
        std::fs::create_dir_all(&f).unwrap();
        assert!(write_atomic(&f, b"new").is_err());
        assert!(f.is_dir(), "the folder is untouched");
        assert!(!tmp_path(&f).exists(), "the temporary file is cleaned up");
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

    fn sorted(mut v: Vec<Entry>) -> Vec<(String, EntryKind, u64)> {
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v.into_iter().map(|e| (e.name, e.kind, e.size)).collect()
    }

    fn e(name: &str, kind: EntryKind, size: u64) -> (String, EntryKind, u64) {
        (name.to_string(), kind, size)
    }

    /// `MemFs` lists its entries with kinds and sizes; missing is `NotFound`, a file or a
    /// check that fails is another error.
    #[test]
    fn mem_list_entries_is_strict() {
        let fs = MemFs::new();
        fs.put("/u/a.dat", b"abc");
        fs.put("/u/.hidden", b"");
        fs.mkdir("/u/sub");
        fs.put("/u/sub/deeper", b"x");
        assert_eq!(sorted(fs.list_entries(Path::new("/u")).unwrap()), vec![e(".hidden", EntryKind::File, 0), e("a.dat", EntryKind::File, 3), e("sub", EntryKind::Dir, 0)]);
        assert_eq!(fs.list_entries(Path::new("/nope")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_ne!(fs.list_entries(Path::new("/u/a.dat")).unwrap_err().kind(), io::ErrorKind::NotFound, "not a folder");
        fs.fail_reads_under("/u/a.dat");
        assert!(fs.list_entries(Path::new("/u")).is_err(), "an entry that can't be checked");
    }

    /// Only the required methods: `list_entries` is the trait's default.
    struct Plain(MemFs, &'static str);

    impl Fs for Plain {
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            self.0.read(p)
        }
        fn write(&self, p: &Path, d: &[u8]) -> io::Result<()> {
            self.0.write(p, d)
        }
        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            if p == Path::new(self.1) {
                return Err(io::Error::other("su: timed out"));
            }
            self.0.info(p)
        }
        fn is_dir(&self, p: &Path) -> io::Result<bool> {
            self.0.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            self.0.create_dir_all(p)
        }
        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
            self.0.fix_app_perms(p)
        }
        fn game_running(&self) -> io::Result<bool> {
            self.0.game_running()
        }
        fn stop_game(&self) -> io::Result<()> {
            self.0.stop_game()
        }
        // As RootFs's: a missing folder's listing fails as a plain error.
        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            self.0.list_dir(p).map_err(|e| io::Error::other(format!("ls: {e}")))
        }
        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            self.0.remove_dir_all(p)
        }
    }

    /// The default `list_entries` tells missing only from `info`, and an entry whose check
    /// fails is an error, never left out.
    #[test]
    fn default_list_entries_is_strict() {
        let fs = Plain(MemFs::new(), "/u/b.dat");
        fs.0.put("/u/a.dat", b"abc");
        fs.0.mkdir("/u/sub");
        assert_eq!(sorted(fs.list_entries(Path::new("/u")).unwrap()), vec![e("a.dat", EntryKind::File, 3), e("sub", EntryKind::Dir, 0)]);
        assert_eq!(fs.list_entries(Path::new("/nope")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_ne!(fs.list_entries(Path::new("/u/a.dat")).unwrap_err().kind(), io::ErrorKind::NotFound);
        fs.0.put("/u/b.dat", b"x");
        assert!(fs.list_entries(Path::new("/u")).unwrap_err().to_string().contains("timed out"));
        let gone = Plain(MemFs::new(), "/v");
        assert_ne!(gone.list_entries(Path::new("/v")).unwrap_err().kind(), io::ErrorKind::NotFound, "missing can't be told");
    }

    #[test]
    fn local_list_entries() {
        let dir = scratch("entries");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a b.dat"), b"12345").unwrap();
        std::fs::write(dir.join(".tmp"), b"").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("a b.dat"), dir.join("link")).unwrap();
        let mut want = vec![e(".tmp", EntryKind::File, 0), e("a b.dat", EntryKind::File, 5)];
        #[cfg(unix)]
        want.push(e("link", EntryKind::Other, 0));
        want.push(e("sub", EntryKind::Dir, 0));
        assert_eq!(sorted(LocalFs.list_entries(&dir).unwrap()), want);
        assert_eq!(LocalFs.list_entries(&dir.join("nope")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_ne!(LocalFs.list_entries(&dir.join("a b.dat")).unwrap_err().kind(), io::ErrorKind::NotFound, "not a folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Both levels of a folder in one call: each subfolder with its own entries (a file
    /// or a link has none). Strict as `list_entries`.
    fn deep_case(fs: &dyn Fs, dir: &Path) {
        type Listed = (String, EntryKind, Vec<(String, EntryKind, u64)>);
        let mut got: Vec<Listed> =
            fs.list_entries_deep(dir).unwrap().into_iter().map(|(e, kids)| (e.name, e.kind, sorted(kids))).collect();
        got.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            got,
            vec![
                ("a.dat".into(), EntryKind::File, vec![]),
                ("empty".into(), EntryKind::Dir, vec![]),
                ("set".into(), EntryKind::Dir, vec![e("b.dat", EntryKind::File, 3), e("deeper", EntryKind::Dir, 0)]),
            ]
        );
        assert_eq!(fs.list_entries_deep(&dir.join("nope")).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn list_entries_deep_lists_two_levels() {
        let fs = MemFs::new();
        fs.put("/d/a.dat", b"1");
        fs.put("/d/set/b.dat", b"123");
        fs.put("/d/set/deeper/c.dat", b"x");
        fs.mkdir("/d/empty");
        deep_case(&fs, Path::new("/d"));
        // The trait's default, from `list_entries`.
        let plain = Plain(fs, "");
        deep_case(&plain, Path::new("/d"));
        let dir = scratch("deep");
        std::fs::create_dir_all(dir.join("set").join("deeper")).unwrap();
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::fs::write(dir.join("a.dat"), b"1").unwrap();
        std::fs::write(dir.join("set").join("b.dat"), b"123").unwrap();
        std::fs::write(dir.join("set").join("deeper").join("c.dat"), b"x").unwrap();
        deep_case(&LocalFs, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder is renamed whole, never over anything already at the new name.
    fn rename_case(fs: &dyn Fs, dir: &Path) {
        let (from, to) = (dir.join(".t.osrs-tmp"), dir.join("t"));
        fs.create_dir_all(&from).unwrap();
        fs.write(&from.join("a.dat"), b"1").unwrap();
        fs.rename_dir(&from, &to, Some("save")).unwrap();
        assert_eq!(fs.read(&to.join("a.dat")).unwrap(), b"1");
        assert_eq!(fs.read(&to.join(SET_COMPLETE)).unwrap(), b"", "marked complete before the rename");
        assert_eq!(fs.read(&to.join(".origin-save")).unwrap(), b"", "its origin marked in the same step");
        assert!(!fs.is_dir(&from).unwrap());
        // Taken: refused, both left as they are.
        fs.create_dir_all(&from).unwrap();
        fs.write(&from.join("b.dat"), b"2").unwrap();
        assert_eq!(fs.rename_dir(&from, &to, None).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs.read(&from.join("b.dat")).unwrap(), b"2");
        assert!(fs.info(&to.join("b.dat")).unwrap().is_none());
        fs.create_dir_all(&dir.join("e")).unwrap();
        assert_eq!(fs.rename_dir(&from, &dir.join("e"), None).unwrap_err().kind(), io::ErrorKind::AlreadyExists, "an empty folder too");
        assert!(fs.rename_dir(&dir.join("nope"), &dir.join("x"), None).is_err());
        // Without an origin, only the mark.
        let mut names = fs.list_dir(&from).unwrap();
        fs.rename_dir(&from, &dir.join("u"), None).unwrap();
        names.push(SET_COMPLETE.to_string());
        names.sort();
        let mut got = fs.list_dir(&dir.join("u")).unwrap();
        got.sort();
        assert_eq!(got, names);
    }

    #[test]
    fn rename_dir_never_replaces() {
        let fs = MemFs::new();
        fs.mkdir("/r");
        rename_case(&fs, Path::new("/r"));
        let dir = scratch("rename");
        rename_case(&LocalFs, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Only empty folders go: a folder with anything in it, a file or a missing path is
    /// an error of its own.
    fn rmdir_case(fs: &dyn Fs, dir: &Path) {
        fs.create_dir_all(&dir.join("empty")).unwrap();
        fs.create_dir_all(&dir.join("full")).unwrap();
        fs.write(&dir.join("full").join("a.dat"), b"1").unwrap();
        fs.write(&dir.join("f.dat"), b"1").unwrap();
        let r = fs.remove_empty_dirs(&[dir.join("empty"), dir.join("full"), dir.join("f.dat"), dir.join("nope")]);
        assert_eq!(r.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false, false, false]);
        assert!(!fs.is_dir(&dir.join("empty")).unwrap());
        assert_eq!(fs.read(&dir.join("full").join("a.dat")).unwrap(), b"1");
        assert_eq!(fs.read(&dir.join("f.dat")).unwrap(), b"1");
    }

    /// `create_dir` claims a folder: it makes `p` only when nothing is there (a folder, a
    /// file) and its parent exists; anything there is `AlreadyExists`, so two writers
    /// can't both have it.
    fn mkdir_case(fs: &dyn Fs, dir: &Path) {
        fs.create_dir(&dir.join("new")).unwrap();
        assert!(fs.is_dir(&dir.join("new")).unwrap());
        assert_eq!(fs.create_dir(&dir.join("new")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        fs.write(&dir.join("f.dat"), b"1").unwrap();
        assert_eq!(fs.create_dir(&dir.join("f.dat")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs.create_dir(&dir.join("no/such")).unwrap_err().kind(), io::ErrorKind::NotFound, "the parent must be there");
    }

    #[test]
    fn create_dir_claims_a_new_folder_only() {
        let fs = MemFs::new();
        fs.mkdir("/r");
        mkdir_case(&fs, Path::new("/r"));
        let dir = scratch("mkdir");
        mkdir_case(&LocalFs, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A renamed folder keeps the times `info` says of it and of what is in it.
    #[test]
    fn mem_rename_dir_keeps_modified_times() {
        let fs = MemFs::new();
        let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        fs.put("/r/a/x.dat", b"1");
        fs.set_modified("/r/a", t);
        fs.set_modified("/r/a/x.dat", t);
        fs.rename_dir(Path::new("/r/a"), Path::new("/r/b"), None).unwrap();
        assert_eq!(fs.info(Path::new("/r/b")).unwrap().unwrap().modified, Some(t));
        assert_eq!(fs.info(Path::new("/r/b/x.dat")).unwrap().unwrap().modified, Some(t));
        assert!(fs.info(Path::new("/r/a")).unwrap().is_none());
    }

    /// A batch of nothing is no command (RootFs sends none), so it is not counted.
    #[test]
    fn counting_skips_empty_batches() {
        let c = counting::Counting::new(MemFs::new());
        assert!(c.remove_files(&[]).is_empty() && c.remove_empty_dirs(&[]).is_empty());
        assert_eq!(c.total(), 0, "{:?}", c.calls());
    }

    /// A step that is refused for a moment (a scanner holding a file on Windows) is tried
    /// again a few times; any other error, or one that stays, is returned.
    #[test]
    fn retry_denied_retries_a_while() {
        let tries = std::cell::Cell::new(0);
        let step = |fail_for: usize| {
            tries.set(0);
            retry_denied(3, std::time::Duration::ZERO, || {
                tries.set(tries.get() + 1);
                if tries.get() <= fail_for { Err(io::Error::from(io::ErrorKind::PermissionDenied)) } else { Ok(()) }
            })
        };
        assert!(step(2).is_ok());
        assert_eq!(tries.get(), 3);
        assert_eq!(step(3).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(tries.get(), 3, "three tries, no more");
        tries.set(0);
        let other = retry_denied(3, std::time::Duration::ZERO, || {
            tries.set(tries.get() + 1);
            Err::<(), _>(io::Error::from(io::ErrorKind::NotFound))
        });
        assert_eq!((other.unwrap_err().kind(), tries.get()), (io::ErrorKind::NotFound, 1));
    }

    #[test]
    fn remove_empty_dirs_removes_only_empty_folders() {
        let fs = MemFs::new();
        fs.mkdir("/r");
        rmdir_case(&fs, Path::new("/r"));
        let dir = scratch("rmdir");
        rmdir_case(&LocalFs, &dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
