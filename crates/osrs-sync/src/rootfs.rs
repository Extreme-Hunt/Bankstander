//! Root (`su`) file access for Android.
//!
//! The script builders are plain functions so they can be tested on any platform;
//! the `Fs` implementation is Android-only.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::fs::FileInfo;

/// The trivial command run through `su` to check that root works.
pub const ROOT_PROBE: &str = "true";

/// Marker printed by `perms_script` (on stdout) and `write_script` (on stderr) when chown
/// fails.
pub const CHOWN_FAILED: &str = "OSRS_CHOWN_FAILED";

/// Printed (on stderr) by every script that finds a symlink where it would work; the
/// script then stops (exit 4) without touching anything.
pub const SYMLINK: &str = "OSRS_SYMLINK";

/// Single-quotes `s` for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `p` as the shell gets it: unchanged (a `\` is an ordinary name character on Android).
/// [`shell_path`] is the check that it is usable.
fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn q(p: &Path) -> String {
    sh_quote(&path_str(p))
}

/// `p` as text for a root script, or an `InvalidInput` error unless it is absolute and
/// UTF-8, so the path the shell works on is exactly the one the app checked.
pub fn shell_path(p: &Path) -> std::io::Result<&str> {
    match p.to_str() {
        Some(s) if s.starts_with('/') => Ok(s),
        _ => Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("not an absolute path: {}", p.display()))),
    }
}

/// How many leading folders of a path are the system's and may be links: `/data/user/0`
/// (a link to `/data/data`) and `/storage/emulated/0`. Everything below them (the game's
/// package folder and down, the sync folder) must not be.
const SYSTEM_DEPTH: usize = 3;

/// A script prefix that stops with [`SYMLINK`] (exit 4) if `p`, or any folder above it
/// below the system's own (see [`SYSTEM_DEPTH`]), is a symlink. It runs in the same
/// script as the command it guards, so the check and the use are one root call.
///
/// Known residual, accepted: a check-then-use race remains inside that one script. A
/// process running as the game's uid could swap a folder for a link between the `[ -L ]`
/// test and the command. That needs the game uid already compromised and exact timing,
/// and closing it would need a different design (`openat`-style walking in a helper
/// binary), which a shell over `su` can't do.
pub fn no_symlinks(p: &str) -> String {
    let names: Vec<&str> = p.split('/').collect();
    let checked: Vec<String> = (SYSTEM_DEPTH + 2..=names.len()).map(|i| sh_quote(&names[..i].join("/"))).collect();
    if checked.is_empty() {
        return String::new();
    }
    format!("for x in {}; do [ -L \"$x\" ] && {{ echo {SYMLINK} >&2; exit 4; }}; done; ", checked.join(" "))
}

fn guard(p: &Path) -> String {
    no_symlinks(&path_str(p))
}

/// Whether `dst` is in app data, where a file must keep the game's owner, mode and
/// SELinux context (the sync folder, in shared storage, has none to keep).
fn in_app_data(dst: &str) -> bool {
    dst.starts_with("/data/")
}

/// Puts the bytes of `staged` (the app's own scratch file) in place of `dst` so that
/// `dst` is always either the old file or the whole new one:
/// - written to `<dst>.osrs-tmp` in the same folder: a stale one from a crash is removed
///   first, and the new one is created private (umask 077, so mode 600) with `set -C`;
/// - checked to be a plain file, not a link, before anything else touches it;
/// - in app data, given `dst`'s owner and SELinux context (a new file: its folder's owner)
///   before it is visible. There is no `chmod` on the temporary name: it is 600 from the
///   start, and every write into app data (`ops::write_target`) runs `fix_app_perms`
///   (600, on the final name) right after;
/// - synced, then renamed over `dst` (atomic on one filesystem).
///
/// Any failure removes the temporary file and stops with `dst` untouched.
///
/// Known residual: mksh's `set -C` refuses an existing regular file, but it opens an
/// existing non-regular one (a device, a FIFO, or a link to one) put at the temporary name
/// between the `rm -f` and the `cat`. Then the bytes go there. The plain-file check
/// stops the file from being used after that, but the bytes are already written. This
/// needs a process running as the game's uid with exact timing (see [`no_symlinks`]).
pub fn write_script(staged: &Path, dst: &Path) -> String {
    let d = path_str(dst);
    let dir = d.rsplit_once('/').map(|(dir, _)| if dir.is_empty() { "/" } else { dir }).unwrap_or("/");
    let mut s = no_symlinks(&d);
    s += &format!(
        "d={}; t={}; f() {{ rm -f -- \"$t\"; exit 1; }}; rm -f -- \"$t\" || f; ( umask 077; set -C; cat -- {} > \"$t\" ) || f; {{ [ -L \"$t\" ] || [ ! -f \"$t\" ]; }} && f; ",
        sh_quote(&d),
        sh_quote(&format!("{d}{}", crate::fs::TMP_SUFFIX)),
        q(staged)
    );
    if in_app_data(&d) {
        s += &format!(
            "if [ -e \"$d\" ]; then o=$(stat -c %u:%g -- \"$d\") || f; c=$(stat -c %C -- \"$d\" 2>/dev/null); \
             else o=$(stat -c %u:%g -- {dir}) || f; c=; fi; \
             chown -h -- \"$o\" \"$t\" || {{ echo {CHOWN_FAILED} >&2; f; }}; \
             {{ [ -n \"$c\" ] && chcon -h -- \"$c\" \"$t\" 2>/dev/null; }} || restorecon -- \"$t\" 2>/dev/null; ",
            dir = sh_quote(dir)
        );
    }
    s += "sync -- \"$t\" 2>/dev/null || sync; mv -f -- \"$t\" \"$d\" || f";
    s
}

/// Makes folder `p` and any missing folders above it.
pub fn mkdir_script(p: &Path) -> String {
    format!("{}mkdir -p -- {}", guard(p), q(p))
}

/// Succeeds if `p` is a folder (and not a link to one).
pub fn is_dir_script(p: &Path) -> String {
    format!("{}test -d {}", guard(p), q(p))
}

/// Why a root script failed: a symlink it refused (the marker on stderr, or on stdout for
/// an `su` that merges the two), or `what` and its stderr.
pub fn su_failure(what: &str, stdout: &[u8], stderr: &str) -> std::io::Error {
    let marked = |text: &str| text.lines().any(|l| l.trim() == SYMLINK);
    if marked(stderr) || marked(&String::from_utf8_lossy(stdout)) {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing to follow a symlink in the game or sync folder")
    } else {
        std::io::Error::other(format!("{what}: {}", stderr.trim()))
    }
}

/// Printed (on stderr) by `read_script` when the file isn't there.
pub const NOT_FOUND: &str = "OSRS_NOT_FOUND";

/// A script prefix that stats `p` (quoted). If `stat` says "No such file or directory",
/// it prints [`NOT_FOUND`] and stops (exit 3). Any other failure, such as "Not a
/// directory" or "Permission denied", stops with stat's message (exit 1), so it is an
/// error and never "missing".
fn missing_check(p: &str) -> String {
    format!(
        "e=$(stat -c %F -- {p} 2>&1 >/dev/null) || {{ case \"$e\" in *'No such file or directory'*) echo {NOT_FOUND} >&2; exit 3;; esac; \
         echo \"$e\" >&2; exit 1; }}; "
    )
}

/// Prints file `p`; if it doesn't exist, says so with [`NOT_FOUND`] and fails, so a
/// missing file can be told from `su` failing (see `missing_check`).
pub fn read_script(p: &Path) -> String {
    let g = guard(p);
    let p = q(p);
    format!("{g}{}cat -- {p}", missing_check(&p))
}

/// The result of running `read_script`: the file, `NotFound` only when the script said
/// so (on stderr, or on stdout for an `su` that merges the two), any other failure (su
/// refused, cat failed) an error of another kind.
pub fn interpret_read(success: bool, stdout: Vec<u8>, stderr: &str) -> std::io::Result<Vec<u8>> {
    if success {
        Ok(stdout)
    } else if said_not_found(&stdout, stderr) {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"))
    } else {
        Err(su_failure("su read failed", &stdout, stderr))
    }
}

/// The result of a read through `su`: `run` is `Err` when `su` couldn't be run at all
/// (its spawn error, `NotFound` when the `su` binary is missing), else (success, stdout,
/// stderr). Only the script's marker means the file is missing: an `su` that can't run is
/// never reported as `NotFound`.
pub fn read_result(run: std::io::Result<(bool, Vec<u8>, String)>) -> std::io::Result<Vec<u8>> {
    match run {
        Ok((success, stdout, stderr)) => interpret_read(success, stdout, &stderr),
        Err(e) => Err(std::io::Error::other(format!("su read failed: {e}"))),
    }
}

/// Removes folder `p` and everything in it.
pub fn remove_dir_script(p: &Path) -> String {
    format!("{}rm -rf -- {}", guard(p), q(p))
}

/// Force-stops the game on every profile (u0 and u10), like Force stop in app info.
pub fn stop_game_script() -> String {
    "am force-stop --user all com.jagex.oldscape.android".to_string()
}

/// Whether `p` is a plain absolute path: `/` then non-empty names, none `.` or `..`.
/// Nothing else is handed to `rm -rf`.
pub fn plain_abs_path(p: &Path) -> bool {
    let s = path_str(p);
    let Some(rest) = s.strip_prefix('/') else { return false };
    rest.split('/').all(|n| !n.is_empty() && n != "." && n != "..")
}

/// Lists `dir`, one name per line, hidden names included, `.` and `..` left out.
pub fn list_dir_script(dir: &Path) -> String {
    format!("{}ls -1A -- {}", guard(dir), q(dir))
}

/// The names in `ls -1A` output. Empty lines and anything holding a `/` are dropped;
/// a name holding a newline comes out as two lines, which account discovery then
/// skips as not a decimal id.
pub fn parse_ls(out: &str) -> Vec<String> {
    out.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.is_empty() && !l.contains('/'))
        .map(str::to_string)
        .collect()
}


/// Gives `dst` the owner of its parent directory, mode 600 and the right SELinux context.
/// Prints `CHOWN_FAILED` if chown fails; the rest still runs.
pub fn perms_script(dst: &Path) -> String {
    let g = guard(dst);
    let dir = dst.parent().map(q).unwrap_or_else(|| sh_quote(""));
    let d = q(dst);
    format!(
        "{g}o=$(stat -c %u:%g -- {dir}) && chown -h -- \"$o\" {d} || echo {CHOWN_FAILED}; \
         chmod -- 600 {d}; restorecon -- {d} 2>/dev/null; true"
    )
}

/// Prints `p`'s size and modification time; if it doesn't exist, says so with
/// [`NOT_FOUND`] and fails, as `read_script` does.
pub fn info_script(p: &Path) -> String {
    let g = guard(p);
    let p = q(p);
    format!("{g}{}stat -c '%s %Y' -- {p}", missing_check(&p))
}

/// Whether a failed script said [`NOT_FOUND`] (on stderr, or on stdout for an `su` that
/// merges the two).
fn said_not_found(stdout: &[u8], stderr: &str) -> bool {
    stderr.lines().any(|l| l.trim() == NOT_FOUND) || String::from_utf8_lossy(stdout).trim() == NOT_FOUND
}

/// The result of running `info_script`: `None` only when the script said the file is
/// missing; any other failure (su refused, stat failed) is an error, never "missing".
pub fn interpret_info(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<Option<FileInfo>> {
    if success {
        parse_stat(&String::from_utf8_lossy(stdout))
            .map(Some)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected stat output"))
    } else if said_not_found(stdout, stderr) {
        Ok(None)
    } else {
        Err(su_failure("su stat failed", stdout, stderr))
    }
}

/// Parses `stat -c '%s %Y'` output.
pub fn parse_stat(out: &str) -> Option<FileInfo> {
    let mut it = out.split_whitespace();
    let size = it.next()?.parse().ok()?;
    let secs: u64 = it.next()?.parse().ok()?;
    Some(FileInfo { size, modified: Some(UNIX_EPOCH + Duration::from_secs(secs)) })
}

/// Interprets `pidof` exit status: 0 running, 1 not running, anything else is an error
/// (missing `pidof`, denied `su`, killed), so callers fail safe.
pub fn interpret_pidof(code: Option<i32>, stderr: &str) -> std::io::Result<bool> {
    match code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        other => Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("pidof check failed (exit {other:?}): {}", stderr.trim()),
        )),
    }
}

/// How long one `su` command may take before it is killed and reported as failed. A hung
/// root daemon would otherwise block the Sync screen for good. Magisk's grant prompt
/// times out after 10 s by default, well inside this.
///
/// Killing the `su` client may leave the root daemon's shell running the script. If it
/// finishes late, a write is still atomic (see [`write_script`]), and its backup was taken
/// before the write was started.
pub const SU_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs `cmd` (stdin closed) and collects its output, like `Command::output`, but kills it
/// and fails with `TimedOut` if it hasn't finished within `timeout`.
pub fn output_with_timeout(cmd: &mut std::process::Command, timeout: Duration) -> std::io::Result<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read both pipes on their own threads so a full pipe never stalls the child.
    fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            buf
        })
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = std::time::Instant::now() + timeout;
    let mut pause = Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            // The reader threads end once the pipes close; nothing waits for them.
            let name = cmd.get_program().to_string_lossy().into_owned();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("{name} did not answer within {} s", timeout.as_secs_f32()),
            ));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    Ok(std::process::Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() })
}

/// Arguments for `su` that run `script` in the global mount namespace.
///
/// Android isolates app data per mount namespace, and `su` started from an app
/// inherits the app's namespace, where other apps' `/data/user/N` folders are hidden.
/// `mount_master` uses `su --mount-master` (Magisk, KernelSU); otherwise the script
/// is wrapped in `nsenter -t 1 -m` (init's namespace).
pub fn su_args(script: &str, mount_master: bool) -> Vec<String> {
    if mount_master {
        vec!["--mount-master".into(), "-c".into(), script.into()]
    } else {
        vec!["-c".into(), format!("nsenter -t 1 -m -- sh -c {}", sh_quote(script))]
    }
}

/// Run once through `su` in a mode to see where it lands. It prints `OSRS_GLOBAL_NS` in
/// init's mount namespace (where other apps' data is visible), `OSRS_OTHER_NS` anywhere
/// else (an `su` that ignored `--mount-master`), and `OSRS_UNKNOWN_NS` when `readlink`
/// gave nothing to compare.
pub const NS_PROBE: &str = "a=$(readlink /proc/self/ns/mnt); b=$(readlink /proc/1/ns/mnt); \
                            if [ -z \"$a\" ] || [ -z \"$b\" ]; then echo OSRS_UNKNOWN_NS; \
                            elif [ \"$a\" = \"$b\" ]; then echo OSRS_GLOBAL_NS; else echo OSRS_OTHER_NS; fi";

/// What [`NS_PROBE`] said through one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// In init's mount namespace.
    Global,
    /// In another namespace (the app's): other apps' data is hidden.
    Other,
    /// Ran, but couldn't tell.
    Unknown,
    /// Didn't run: su refused, or printed its usage for a flag it doesn't know.
    NoAnswer,
}

/// Reads [`NS_PROBE`]'s output.
pub fn ns_probe_result(stdout: &[u8]) -> Probe {
    let out = String::from_utf8_lossy(stdout);
    out.lines()
        .map(str::trim)
        .find_map(|l| match l {
            "OSRS_GLOBAL_NS" => Some(Probe::Global),
            "OSRS_OTHER_NS" => Some(Probe::Other),
            "OSRS_UNKNOWN_NS" => Some(Probe::Unknown),
            _ => None,
        })
        .unwrap_or(Probe::NoAnswer)
}

/// How root scripts reach the global mount namespace (see [`su_args`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NsMode {
    MountMaster,
    Nsenter,
}

/// The decision from the probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// This mode reaches the global namespace, or ran and couldn't tell (as before).
    Use(NsMode),
    /// Root works, but neither mode reaches the global namespace: the game's files are
    /// invisible. The mode that ran is used, and the user is told ([`NAMESPACE_NOTE`]).
    Isolated(NsMode),
    /// su answered in neither mode (refused): no root. "Check again" asks again.
    NoAnswer,
}

/// What the user is told when root works but can't see other apps' data.
pub const NAMESPACE_NOTE: &str =
    "Root works but can't see other apps' data (mount namespace). Check your root manager's mount settings.";

/// The mode to use, from the probe through `--mount-master` (`mount_master`) and, only if
/// that didn't reach the global namespace, the probe through `nsenter`. The order of
/// preference: a mode that reaches it; a mode that ran but couldn't tell, `--mount-master`
/// first; a mode that ran elsewhere (isolated); else no answer.
pub fn pick_mode(mount_master: Probe, nsenter: impl FnOnce() -> std::io::Result<Probe>) -> std::io::Result<Pick> {
    use NsMode::*;
    if mount_master == Probe::Global {
        return Ok(Pick::Use(MountMaster));
    }
    let ns = nsenter()?;
    Ok(match (mount_master, ns) {
        (_, Probe::Global) => Pick::Use(Nsenter),
        (Probe::Unknown, _) => Pick::Use(MountMaster),
        (_, Probe::Unknown) => Pick::Use(Nsenter),
        (Probe::Other, _) => Pick::Isolated(MountMaster),
        (_, Probe::Other) => Pick::Isolated(Nsenter),
        _ => Pick::NoAnswer,
    })
}

/// Remembers that an `su` command timed out: a hung root daemon would make every later
/// command wait the whole [`SU_TIMEOUT`] too, so they fail at once until "Check again".
#[derive(Default)]
pub struct Hung(std::sync::atomic::AtomicBool);

impl Hung {
    /// Runs `f` unless an earlier run timed out; a `TimedOut` error from `f` marks it.
    pub fn guard<T>(&self, f: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        use std::sync::atomic::Ordering;
        if self.0.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "root access did not answer earlier; tap Check again to retry",
            ));
        }
        let r = f();
        if matches!(&r, Err(e) if e.kind() == std::io::ErrorKind::TimedOut) {
            self.0.store(true, Ordering::Relaxed);
        }
        r
    }

    /// Forgets a timeout ("Check again").
    pub fn clear(&self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// File access through `su -c`. Only implements `Fs` on Android.
pub struct RootFs {
    /// App-writable scratch directory used to stage writes.
    pub tmp_dir: PathBuf,
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use crate::fs::Fs;
    use std::io;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    /// How `su` reaches the global namespace ([`pick_mode`]), remembered for the process,
    /// also when su didn't answer (so a refusal doesn't cost two probes per call), until
    /// "Check again".
    static PICK: std::sync::Mutex<Option<Pick>> = std::sync::Mutex::new(None);

    fn pick() -> Option<Pick> {
        *PICK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `su` works, remembered for the process until "Check again" or a later
    /// `su` command succeeds.
    const ROOT_UNKNOWN: u8 = 0;
    const ROOT_OK: u8 = 1;
    const ROOT_NONE: u8 = 2;
    static ROOT: AtomicU8 = AtomicU8::new(ROOT_UNKNOWN);

    /// Set by an `su` command that timed out; see [`Hung`].
    static HUNG: Hung = Hung(std::sync::atomic::AtomicBool::new(false));

    /// Runs `su` with `script`, killed after [`SU_TIMEOUT`]. A timeout also means no root
    /// for now: the next operation says so, and "Check again" retries.
    fn run_su(script: &str, mount_master: bool) -> io::Result<Output> {
        HUNG.guard(|| output_with_timeout(Command::new("su").args(su_args(script, mount_master)), SU_TIMEOUT))
            .map_err(|e| match e.kind() {
                io::ErrorKind::TimedOut => {
                    ROOT.store(ROOT_NONE, Ordering::Relaxed);
                    e
                }
                io::ErrorKind::NotFound => io::Error::new(io::ErrorKind::NotFound, "root access unavailable: `su` binary not found"),
                _ => io::Error::new(e.kind(), format!("failed to run su: {e}")),
            })
    }

    /// Runs `script` as root in the global mount namespace. A run that succeeds shows
    /// root works.
    fn su(script: &str) -> io::Result<Output> {
        let out = su_mode(script)?;
        if out.status.success() {
            ROOT.store(ROOT_OK, Ordering::Relaxed);
        }
        Ok(out)
    }

    /// Runs `script` in the mode that reaches the global namespace, choosing it first with
    /// [`NS_PROBE`] and [`pick_mode`] (remembered).
    fn su_mode(script: &str) -> io::Result<Output> {
        let pick = match pick() {
            Some(p) => p,
            None => {
                let probe = |mount_master| run_su(NS_PROBE, mount_master).map(|out| ns_probe_result(&out.stdout));
                let p = pick_mode(probe(true)?, || probe(false))?;
                if let Pick::Isolated(mode) = p {
                    log::warn!("su ({mode:?}) runs outside init's mount namespace: other apps' data is hidden");
                }
                *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                p
            }
        };
        let nsenter = matches!(pick, Pick::Use(NsMode::Nsenter) | Pick::Isolated(NsMode::Nsenter));
        run_su(script, !nsenter)
    }

    fn su_ok(script: &str) -> io::Result<Output> {
        let out = su(script)?;
        if out.status.success() {
            Ok(out)
        } else {
            Err(su_failure(&format!("su command failed ({})", out.status), &out.stdout, &String::from_utf8_lossy(&out.stderr)))
        }
    }

    impl Fs for RootFs {
        /// `NotFound` only when the file truly isn't there (see `read_script`).
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            // A spawn error (NotFound when `su` is missing) is mapped to Other by
            // `read_result`: only the script's marker means the file isn't there.
            shell_path(p)?;
            let run = su(&read_script(p)).map(|out| (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned()));
            read_result(run)
        }

        /// Atomic: see `write_script`.
        fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
            shell_path(p)?;
            std::fs::create_dir_all(&self.tmp_dir)?;
            let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp = self.tmp_dir.join(format!("osrs-{n}.tmp"));
            let result = std::fs::write(&tmp, data).and_then(|_| su_ok(&write_script(&tmp, p)).map(|_| ()));
            let _ = std::fs::remove_file(&tmp);
            result
        }

        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            shell_path(p)?;
            let out = su(&info_script(p))?;
            interpret_info(out.status.success(), &out.stdout, &String::from_utf8_lossy(&out.stderr))
        }

        fn is_dir(&self, p: &Path) -> bool {
            shell_path(p).is_ok() && su(&is_dir_script(p)).map(|o| o.status.success()).unwrap_or(false)
        }

        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            shell_path(p)?;
            su_ok(&mkdir_script(p)).map(|_| ())
        }

        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
            if !in_app_data(shell_path(p)?) {
                return Ok(None);
            }
            let out = su_ok(&perms_script(p))?;
            if String::from_utf8_lossy(&out.stdout).contains(CHOWN_FAILED) {
                Ok(Some(format!("chown failed on {}", path_str(p))))
            } else {
                Ok(None)
            }
        }

        fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
            shell_path(p)?;
            let out = su_ok(&list_dir_script(p))?;
            Ok(parse_ls(&String::from_utf8_lossy(&out.stdout)))
        }

        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            if shell_path(p).is_err() || !plain_abs_path(p) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not removing {}: not a plain absolute path", path_str(p))));
            }
            su_ok(&remove_dir_script(p)).map(|_| ())
        }

        /// `su` missing (spawn fails: not found), refused or failing (non-zero exit) on a
        /// trivial command all mean no root.
        fn root_ok(&self) -> bool {
            match ROOT.load(Ordering::Relaxed) {
                ROOT_OK => true,
                ROOT_NONE => false,
                _ => {
                    let ok = su_ok(ROOT_PROBE).is_ok();
                    ROOT.store(if ok { ROOT_OK } else { ROOT_NONE }, Ordering::Relaxed);
                    ok
                }
            }
        }

        /// [`NAMESPACE_NOTE`] when root works but can't reach the game's data.
        fn root_note(&self) -> Option<String> {
            matches!(pick(), Some(Pick::Isolated(_))).then(|| NAMESPACE_NOTE.to_string())
        }

        fn recheck_root(&self) {
            *PICK.lock().unwrap_or_else(|e| e.into_inner()) = None;
            ROOT.store(ROOT_UNKNOWN, Ordering::Relaxed);
            HUNG.clear();
        }

        fn stop_game(&self) -> io::Result<()> {
            su_ok(&stop_game_script()).map(|_| ())
        }

        fn game_running(&self) -> io::Result<bool> {
            let out = su("pidof com.jagex.oldscape.android")?;
            interpret_pidof(out.status.code(), &String::from_utf8_lossy(&out.stderr))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_spaces_and_quotes() {
        assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
        assert_eq!(sh_quote("it's"), r#"'it'\''s'"#);
    }
    #[test]
    fn write_script_quotes_paths() {
        let s = write_script("/cache/it's.tmp".as_ref(), "/a/it's/entry swaps.dat".as_ref());
        assert!(s.starts_with(r"d='/a/it'\''s/entry swaps.dat'; t='/a/it'\''s/entry swaps.dat.osrs-tmp'; "), "{s}");
        assert!(s.contains(r"cat -- '/cache/it'\''s.tmp' > "), "{s}");
    }
    const GAME_FILE: &str = "/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1/entryswaps.dat";

    /// The path reaches the shell as given (a `\` is a name character on Android), and
    /// only an absolute UTF-8 path is used at all.
    #[test]
    fn rootfs_paths_are_not_rewritten() {
        assert_eq!(q(Path::new(r"/a/b\..\c")), r"'/a/b\..\c'");
        assert!(plain_abs_path(Path::new(r"/a/b\..\c")), "one odd name, not a parent step");
        assert_eq!(shell_path(Path::new(r"/a/b\c")).unwrap(), r"/a/b\c");
        for bad in ["", "relative/x", "x"] {
            assert_eq!(shell_path(Path::new(bad)).unwrap_err().kind(), std::io::ErrorKind::InvalidInput, "{bad:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            assert!(shell_path(Path::new(std::ffi::OsStr::from_bytes(b"/a/\xff"))).is_err(), "not UTF-8");
        }
    }

    /// Every script that touches a path first refuses, in the same script, a symlink at the
    /// path or at any folder above it below the system's own (`/data/user/0`, itself a
    /// link, and `/storage/emulated/0`).
    #[test]
    fn rootfs_scripts_refuse_symlinks() {
        let base = "/data/user/0/com.jagex.oldscape.android";
        let guard = format!(
            "for x in '{base}' '{base}/files' '{base}/files/Old School Runescape' '{base}/files/Old School Runescape/users' \
             '{base}/files/Old School Runescape/users/1' '{GAME_FILE}'; do [ -L \"$x\" ] && {{ echo OSRS_SYMLINK >&2; exit 4; }}; done; "
        );
        assert_eq!(no_symlinks(GAME_FILE), guard);
        let p = Path::new(GAME_FILE);
        let builders: [(&str, fn(&Path) -> String); 7] = [
            ("read", read_script),
            ("info", info_script),
            ("list", list_dir_script),
            ("rm", remove_dir_script),
            ("mkdir", mkdir_script),
            ("is_dir", is_dir_script),
            ("perms", perms_script),
        ];
        for (name, build) in builders {
            assert!(build(p).starts_with(&guard), "{name}: {}", build(p));
        }
        assert!(write_script("/cache/osrs-1.tmp".as_ref(), p).starts_with(&guard));
        assert!(no_symlinks("/storage/emulated/0/Documents/bankstander").starts_with("for x in '/storage/emulated/0/Documents' "));
        assert_eq!(no_symlinks("/a/b/c"), "", "nothing below the system's folders");
        // chown never follows a link either.
        assert!(perms_script(p).contains("chown -h -- \"$o\" "));
        // The refusal is an error that says so, never "not found".
        let e = interpret_read(false, Vec::new(), "OSRS_SYMLINK\n").unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound);
        assert!(e.to_string().contains("symlink"), "{e}");
        assert!(interpret_info(false, b"", "OSRS_SYMLINK\n").unwrap_err().to_string().contains("symlink"));
        assert!(su_failure("su command failed", b"", "OSRS_SYMLINK\n").to_string().contains("symlink"));
        // An su that merges stderr into stdout.
        assert!(su_failure("su command failed", b"OSRS_SYMLINK\n", "").to_string().contains("symlink"));
        assert!(interpret_read(false, b"OSRS_SYMLINK\n".to_vec(), "").unwrap_err().to_string().contains("symlink"));
    }

    /// A write never changes the target until the new file is whole: it is written to
    /// `<target>.osrs-tmp` in the same folder (a stale one removed first, a new one made
    /// exclusively), given the target's owner, mode and SELinux context, synced, and only
    /// then renamed over the target. Any failure removes the temporary file and stops.
    #[test]
    fn rootfs_write_is_atomic() {
        let s = write_script("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref());
        let at = |part: &str| s.find(part).unwrap_or_else(|| panic!("{part:?} not in {s}"));
        let vars = format!("d='{GAME_FILE}'; t='{GAME_FILE}.osrs-tmp'; f() {{ rm -f -- \"$t\"; exit 1; }}; ");
        let steps = [
            vars.as_str(),
            "rm -f -- \"$t\" || f; ",
            // Created private (600) from the start; no chmod on a name in the game's folder.
            "( umask 077; set -C; cat -- '/cache/osrs-1.tmp' > \"$t\" ) || f; ",
            // Whatever was opened must be a plain file now, not a link or device put there.
            "{ [ -L \"$t\" ] || [ ! -f \"$t\" ]; } && f; ",
            // An existing target keeps its owner and context.
            "if [ -e \"$d\" ]; then o=$(stat -c %u:%g -- \"$d\") || f; c=$(stat -c %C -- \"$d\" 2>/dev/null); ",
            // A new one gets its folder's owner.
            "else o=$(stat -c %u:%g -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1') || f; c=; fi; ",
            "chown -h -- \"$o\" \"$t\" || { echo OSRS_CHOWN_FAILED >&2; f; }; ",
            "{ [ -n \"$c\" ] && chcon -h -- \"$c\" \"$t\" 2>/dev/null; } || restorecon -- \"$t\" 2>/dev/null; ",
            "sync -- \"$t\" 2>/dev/null || sync; ",
            "mv -f -- \"$t\" \"$d\" || f",
        ];
        let mut last = 0;
        for step in steps {
            let i = at(step);
            assert!(i >= last, "{step:?} out of order in {s}");
            last = i;
        }
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f"));
        // Nothing but the rename writes to the target, and nothing follows a link by chmod.
        assert!(!s.contains("cp ") && !s.contains("> \"$d\"") && !s.contains("chmod"), "{s}");
        // The sync folder (shared storage) has no owner or context to keep.
        let s = write_script("/cache/osrs-2.tmp".as_ref(), "/storage/emulated/0/Documents/bankstander/current/u0-1/entryswaps.dat".as_ref());
        assert!(!s.contains("chown") && !s.contains("chmod") && !s.contains("restorecon"), "{s}");
        assert!(s.contains("( umask 077; set -C; cat -- '/cache/osrs-2.tmp' > \"$t\" ) || f; "), "{s}");
        assert!(s.contains("&& f; sync -- "), "{s}");
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f"));
    }

    /// Runs the scripts in a real POSIX `sh` (`/tmp` must exist; on Windows, Git Bash).
    /// Ignored by default: it needs a shell. `cargo test -p osrs-sync -- --ignored sh_`.
    #[test]
    #[ignore]
    fn sh_scripts_behave() {
        let sh = |script: &str| {
            let out = std::process::Command::new("sh").arg("-c").arg(script).output().expect("sh");
            (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let root = format!("/tmp/osrs-sync-sh-{}", std::process::id());
        let dir = format!("{root}/a b/c/it's");
        let file = format!("{dir}/f.dat");
        let staged = format!("{root}/staged");
        let p = |s: &str| PathBuf::from(s);
        assert!(sh(&mkdir_script(&p(&dir))).0);
        assert!(sh(&is_dir_script(&p(&dir))).0);
        // Missing: the marker, not an error.
        let (ok, out, err) = sh(&info_script(&p(&file)));
        assert!(interpret_info(ok, out.as_bytes(), &err).unwrap().is_none(), "{err}");
        let (ok, out, err) = sh(&read_script(&p(&file)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        // A stat that fails for another reason (a path through a file) is an error.
        assert!(sh(&format!("printf x > {}", sh_quote(&format!("{dir}/plain")))).0);
        let under_file = p(&format!("{dir}/plain/f.dat"));
        let (ok, out, err) = sh(&info_script(&under_file));
        assert!(interpret_info(ok, out.as_bytes(), &err).is_err(), "not missing: {err}");
        let (ok, out, err) = sh(&read_script(&under_file));
        assert_ne!(interpret_read(ok, out.into_bytes(), &err).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{err}");
        assert!(sh(&format!("rm -f -- {}", sh_quote(&format!("{dir}/plain")))).0);
        // A new file, then over an old one with a stale temporary file there.
        assert!(sh(&format!("printf one > {}", sh_quote(&staged))).0);
        let (ok, _, err) = sh(&write_script(&p(&staged), &p(&file)));
        assert!(ok, "{err}");
        assert!(sh(&format!("printf stale > {}", sh_quote(&format!("{file}.osrs-tmp")))).0);
        assert!(sh(&format!("printf two > {}", sh_quote(&staged))).0);
        let (ok, _, err) = sh(&write_script(&p(&staged), &p(&file)));
        assert!(ok, "{err}");
        let (ok, out, err) = sh(&read_script(&p(&file)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap(), b"two");
        let (_, out, _) = sh(&list_dir_script(&p(&dir)));
        assert_eq!(parse_ls(&out), vec!["f.dat"], "no temporary file left");
        // The staged file can't be read: the write fails and the old file stays.
        let (ok, _, _) = sh(&write_script(&p(&format!("{root}/nope")), &p(&file)));
        assert!(!ok);
        let (ok, out, err) = sh(&read_script(&p(&file)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap(), b"two");
        let (_, out, _) = sh(&list_dir_script(&p(&dir)));
        assert_eq!(parse_ls(&out), vec!["f.dat"]);
        let (ok, out, err) = sh(&info_script(&p(&file)));
        assert_eq!(interpret_info(ok, out.as_bytes(), &err).unwrap().unwrap().size, 3);
        assert!(sh(&remove_dir_script(&p(&root))).0);
        assert!(!sh(&is_dir_script(&p(&root))).0);
        // The namespace probe runs and says one or the other.
        assert_ne!(ns_probe_result(sh(NS_PROBE).1.as_bytes()), Probe::NoAnswer);
        // The app-data scripts (chown, chcon) at least parse.
        for s in [write_script(&p(&staged), Path::new(GAME_FILE)), perms_script(Path::new(GAME_FILE))] {
            let (ok, _, err) = sh(&format!("set -n; {s}"));
            assert!(ok, "{err}: {s}");
        }
    }

    /// A command that doesn't finish in time is killed and reported as timed out; one that
    /// does gives its output as usual.
    #[test]
    fn a_hung_command_times_out() {
        use std::process::Command;
        use std::time::{Duration, Instant};
        #[cfg(windows)]
        let (mut slow, mut quick) = {
            let mut slow = Command::new("ping");
            slow.args(["-n", "30", "127.0.0.1"]);
            let mut quick = Command::new("cmd");
            quick.args(["/C", "echo hi& echo oops 1>&2& exit 3"]);
            (slow, quick)
        };
        #[cfg(not(windows))]
        let (mut slow, mut quick) = {
            let mut slow = Command::new("sleep");
            slow.arg("30");
            let mut quick = Command::new("sh");
            quick.args(["-c", "echo hi; echo oops >&2; exit 3"]);
            (slow, quick)
        };
        let start = Instant::now();
        let e = output_with_timeout(&mut slow, Duration::from_millis(300)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(10), "killed, not waited for");
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(e.to_string().contains("did not answer within"), "{e}");
        let out = output_with_timeout(&mut quick, Duration::from_secs(20)).unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hi");
        assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), "oops");
        assert_eq!(SU_TIMEOUT, Duration::from_secs(30));
    }

    #[test]
    fn rootfs_list_dir_script_quotes_path() {
        let s = list_dir_script("/data/user/0/x/Old School Runescape/users".as_ref());
        assert!(s.ends_with("; ls -1A -- '/data/user/0/x/Old School Runescape/users'"), "{s}");
        assert_eq!(list_dir_script("/a/it's".as_ref()), r"ls -1A -- '/a/it'\''s'");
        // Run through su the same way as every other command.
        assert_eq!(su_args(&s, true)[2], s);
    }
    #[test]
    fn rootfs_remove_script_quotes_path() {
        let s = remove_dir_script("/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/5555555555555555555".as_ref());
        assert!(s.ends_with("; rm -rf -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/5555555555555555555'"), "{s}");
        assert_eq!(remove_dir_script("/a/it's/1".as_ref()), r"rm -rf -- '/a/it'\''s/1'");
        // Run through su the same way as every other command.
        assert_eq!(su_args(&s, true)[2], s);
        assert_eq!(su_args(&s, false)[1], format!("nsenter -t 1 -m -- sh -c {}", sh_quote(&s)));
        // Only a plain absolute path is ever handed to rm -rf.
        for p in ["/data/user/0/x/users/1", "/a b/c's/2", "/storage/emulated/0/Documents/bankstander/current/u0-1"] {
            assert!(plain_abs_path(p.as_ref()), "{p}");
        }
        for p in ["", "/", "relative/1", "/a/../1", "/a/./1", "//", "/a//1"] {
            assert!(!plain_abs_path(p.as_ref()), "{p}");
        }
    }
    #[test]
    fn rootfs_read_not_found_only_when_missing() {
        let s = read_script("/a b/it's.txt".as_ref());
        // Only "No such file or directory" is a missing file; any other stat failure is an error.
        let miss = r#"e=$(stat -c %F -- '/a b/it'\''s.txt' 2>&1 >/dev/null) || { case "$e" in *'No such file or directory'*) echo OSRS_NOT_FOUND >&2; exit 3;; esac; echo "$e" >&2; exit 1; }; "#;
        assert_eq!(s, format!(r"{miss}cat -- '/a b/it'\''s.txt'"));
        assert_eq!(interpret_read(true, b"k\n".to_vec(), "").unwrap(), b"k\n");
        // The file isn't there: the script says so.
        let e = interpret_read(false, Vec::new(), "OSRS_NOT_FOUND\n").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        // su refused or failed, or cat failed: an error, never "not found".
        for err in ["", "Permission denied", "su: denied", "cat: /x: No such file or directory"] {
            let e = interpret_read(false, Vec::new(), err).unwrap_err();
            assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{err:?}");
        }
        // An su that merges stderr into stdout: the marker on stdout counts too.
        let e = interpret_read(false, b"OSRS_NOT_FOUND\n".to_vec(), "").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        assert_ne!(interpret_read(false, b"x OSRS_NOT_FOUND\n".to_vec(), "").unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }
    /// `info` says "missing" only on the script's marker; any other failure (su refused,
    /// stat failed) is an error.
    #[test]
    fn rootfs_info_missing_only_on_the_marker() {
        let s = info_script("/a b/it's.dat".as_ref());
        let miss = r#"e=$(stat -c %F -- '/a b/it'\''s.dat' 2>&1 >/dev/null) || { case "$e" in *'No such file or directory'*) echo OSRS_NOT_FOUND >&2; exit 3;; esac; echo "$e" >&2; exit 1; }; "#;
        assert_eq!(s, format!(r"{miss}stat -c '%s %Y' -- '/a b/it'\''s.dat'"));
        let i = interpret_info(true, b"12 1700000000\n", "").unwrap().unwrap();
        assert_eq!(i.size, 12);
        assert!(interpret_info(false, b"", "OSRS_NOT_FOUND\n").unwrap().is_none());
        assert!(interpret_info(false, b"OSRS_NOT_FOUND\n", "").unwrap().is_none(), "an su that merges stderr");
        for err in ["", "su: denied", "stat: Permission denied"] {
            assert!(interpret_info(false, b"", err).is_err(), "{err:?}");
        }
        assert!(interpret_info(true, b"garbage", "").is_err());
    }
    #[test]
    fn rootfs_read_su_missing_is_not_not_found() {
        // `su` can't be spawned (the binary is missing): not a missing file.
        let spawn = std::io::Error::new(std::io::ErrorKind::NotFound, "root access unavailable: `su` binary not found");
        let e = read_result(Err(spawn)).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound);
        assert!(e.to_string().contains("`su` binary not found"), "says why: {e}");
        // The script's marker still is.
        assert_eq!(read_result(Ok((false, Vec::new(), "OSRS_NOT_FOUND\n".into()))).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert_eq!(read_result(Ok((true, b"k".to_vec(), String::new()))).unwrap(), b"k");
    }
    #[test]
    fn rootfs_stop_game_script() {
        let s = stop_game_script();
        assert_eq!(s, "am force-stop --user all com.jagex.oldscape.android");
        assert_eq!(su_args(&s, true)[2], s);
    }
    /// After a timeout, `su` is not run again (each call would wait the whole timeout)
    /// until "Check again".
    #[test]
    fn a_timeout_stops_later_su_calls_until_check_again() {
        let hung = Hung::default();
        let runs = std::cell::Cell::new(0);
        let run = |ok: bool| {
            hung.guard(|| {
                runs.set(runs.get() + 1);
                if ok {
                    Ok(())
                } else {
                    Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "su did not answer within 30 s"))
                }
            })
        };
        assert!(run(true).is_ok());
        assert_eq!(run(false).unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        let e = run(true).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(e.to_string().contains("Check again"), "{e}");
        assert_eq!(runs.get(), 2, "not run while hung");
        hung.clear();
        assert!(run(true).is_ok());
        assert_eq!(runs.get(), 3);
    }
    #[test]
    fn parse_ls_lines() {
        assert_eq!(parse_ls("123\r\n456\n\nbad/name\n.hidden\n"), vec!["123", "456", ".hidden"]);
        assert!(parse_ls("").is_empty());
    }
    #[test]
    fn perms_script_uses_parent_owner() {
        let s = perms_script("/data/user/10/x/y z/f.dat".as_ref());
        assert!(s.contains("; o=$(stat -c %u:%g -- '/data/user/10/x/y z') && chown -h -- \"$o\" '/data/user/10/x/y z/f.dat'"), "{s}");
        assert!(s.contains("chmod -- 600 '/data/user/10/x/y z/f.dat'"));
    }
    #[test]
    fn su_args_mount_master() {
        assert_eq!(su_args("cat '/a b'", true), vec!["--mount-master", "-c", "cat '/a b'"]);
    }
    #[test]
    fn su_args_nsenter_quotes_script() {
        assert_eq!(
            su_args("cat '/a b'", false),
            vec!["-c".to_string(), r#"nsenter -t 1 -m -- sh -c 'cat '\''/a b'\'''"#.to_string()]
        );
    }
    /// The namespace probe says whether the script ran in init's mount namespace (where
    /// other apps' data is visible), ran elsewhere, couldn't tell (`readlink` gave nothing),
    /// or didn't run at all.
    #[test]
    fn ns_probe_output() {
        assert_eq!(ns_probe_result(b"OSRS_GLOBAL_NS\n"), Probe::Global);
        assert_eq!(ns_probe_result(b"OSRS_OTHER_NS\r\n"), Probe::Other);
        assert_eq!(ns_probe_result(b"OSRS_UNKNOWN_NS\n"), Probe::Unknown);
        // su refused, or printed its usage for an unknown --mount-master.
        assert_eq!(ns_probe_result(b""), Probe::NoAnswer);
        assert_eq!(ns_probe_result(b"Usage: su [options]\n"), Probe::NoAnswer);
        assert!(NS_PROBE.contains("/proc/self/ns/mnt") && NS_PROBE.contains("/proc/1/ns/mnt"));
        // Empty readlink results are not "the same namespace".
        assert!(NS_PROBE.contains("[ -z \"$a\" ] || [ -z \"$b\" ]; then echo OSRS_UNKNOWN_NS"), "{NS_PROBE}");
    }

    /// `--mount-master` is used when it reaches the global namespace. An `su` that ignores
    /// the flag (stays in the app's namespace, where the game's files look missing) or
    /// doesn't know it falls back to `nsenter`. A mode that ran but couldn't tell is kept,
    /// as before. When both ran and neither reached it, the mode is kept but marked
    /// isolated (the user is told). When su answered in neither, that is the decision too.
    #[test]
    fn mount_mode_choice() {
        use NsMode::*;
        use Probe::*;
        let never = || -> std::io::Result<Probe> { panic!("nsenter probed needlessly") };
        assert_eq!(pick_mode(Global, never).unwrap(), Pick::Use(MountMaster));
        assert_eq!(pick_mode(Other, || Ok(Global)).unwrap(), Pick::Use(Nsenter));
        assert_eq!(pick_mode(NoAnswer, || Ok(Global)).unwrap(), Pick::Use(Nsenter));
        assert_eq!(pick_mode(Unknown, || Ok(Global)).unwrap(), Pick::Use(Nsenter));
        assert_eq!(pick_mode(Unknown, || Ok(Other)).unwrap(), Pick::Use(MountMaster));
        assert_eq!(pick_mode(Unknown, || Ok(NoAnswer)).unwrap(), Pick::Use(MountMaster));
        assert_eq!(pick_mode(Other, || Ok(Unknown)).unwrap(), Pick::Use(Nsenter));
        assert_eq!(pick_mode(NoAnswer, || Ok(Unknown)).unwrap(), Pick::Use(Nsenter));
        assert_eq!(pick_mode(Other, || Ok(Other)).unwrap(), Pick::Isolated(MountMaster));
        assert_eq!(pick_mode(Other, || Ok(NoAnswer)).unwrap(), Pick::Isolated(MountMaster));
        assert_eq!(pick_mode(NoAnswer, || Ok(Other)).unwrap(), Pick::Isolated(Nsenter));
        assert_eq!(pick_mode(NoAnswer, || Ok(NoAnswer)).unwrap(), Pick::NoAnswer);
        assert!(pick_mode(Other, || Err(std::io::Error::other("spawn"))).is_err());
        assert_eq!(
            NAMESPACE_NOTE,
            "Root works but can't see other apps' data (mount namespace). Check your root manager's mount settings."
        );
    }
    #[test]
    fn pidof_exit_codes() {
        assert!(interpret_pidof(Some(0), "").unwrap());
        assert!(!interpret_pidof(Some(1), "").unwrap());
        let e = interpret_pidof(Some(127), "pidof: not found\n").unwrap_err();
        assert!(e.to_string().contains("pidof: not found"));
        assert!(interpret_pidof(None, "killed").is_err());
    }
    #[test]
    fn parse_stat_output() {
        let i = parse_stat("1234 1700000000\n").unwrap();
        assert_eq!(i.size, 1234);
        assert_eq!(
            i.modified,
            Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        );
        assert!(parse_stat("garbage").is_none());
    }
}
