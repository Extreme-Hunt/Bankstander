//! Root (`su`) file access for Android.
//!
//! The script builders are plain functions so they can be tested on any platform;
//! the `Fs` implementation is Android-only.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::fs::FileInfo;

/// The trivial command run through `su` to check that root works.
pub const ROOT_PROBE: &str = "true";

/// Marker printed by `perms_script` when chown fails.
pub const CHOWN_FAILED: &str = "OSRS_CHOWN_FAILED";

/// Single-quotes `s` for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn q(p: &Path) -> String {
    sh_quote(&path_str(p))
}

/// Copies `tmp` over `dst`, then removes `tmp`.
pub fn write_script(tmp: &Path, dst: &Path) -> String {
    format!("cp {} {} && rm -f {}", q(tmp), q(dst), q(tmp))
}

/// Printed (on stderr) by `read_script` when the file isn't there.
pub const NOT_FOUND: &str = "OSRS_NOT_FOUND";

/// Prints file `p`; if it doesn't exist, says so with [`NOT_FOUND`] and fails, so a
/// missing file can be told from `su` failing.
pub fn read_script(p: &Path) -> String {
    let p = q(p);
    format!("[ -e {p} ] || {{ echo {NOT_FOUND} >&2; exit 3; }}; cat {p}")
}

/// The result of running `read_script`: the file, `NotFound` only when the script said
/// so (on stderr, or on stdout for an `su` that merges the two), any other failure (su
/// refused, cat failed) an error of another kind.
pub fn interpret_read(success: bool, stdout: Vec<u8>, stderr: &str) -> std::io::Result<Vec<u8>> {
    if success {
        Ok(stdout)
    } else if stderr.lines().any(|l| l.trim() == NOT_FOUND) || String::from_utf8_lossy(&stdout).trim() == NOT_FOUND {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"))
    } else {
        Err(std::io::Error::other(format!("su read failed: {}", stderr.trim())))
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
    format!("rm -rf -- {}", q(p))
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
    format!("ls -1A {}", q(dir))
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
    let dir = dst.parent().map(q).unwrap_or_else(|| sh_quote(""));
    let d = q(dst);
    format!(
        "o=$(stat -c %u:%g {dir}) && chown \"$o\" {d} || echo {CHOWN_FAILED}; \
         chmod 600 {d}; restorecon {d} 2>/dev/null; true"
    )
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

/// True when `su --mount-master` failed because `su` doesn't know the flag:
/// non-zero exit, no output, and usage/unknown-option text on stderr.
pub fn mount_master_unsupported(success: bool, stdout: &[u8], stderr: &str) -> bool {
    if success || !stdout.is_empty() {
        return false;
    }
    let e = stderr.to_lowercase();
    ["usage", "unrecognized option", "unknown option", "invalid option", "illegal option"]
        .iter()
        .any(|m| e.contains(m))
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

    /// Which global-namespace mode works, remembered for the process.
    const MODE_UNKNOWN: u8 = 0;
    const MODE_MOUNT_MASTER: u8 = 1;
    const MODE_NSENTER: u8 = 2;
    static MODE: AtomicU8 = AtomicU8::new(MODE_UNKNOWN);

    /// Whether `su` works, remembered for the process until "Check again" or a later
    /// `su` command succeeds.
    const ROOT_UNKNOWN: u8 = 0;
    const ROOT_OK: u8 = 1;
    const ROOT_NONE: u8 = 2;
    static ROOT: AtomicU8 = AtomicU8::new(ROOT_UNKNOWN);

    fn run_su(script: &str, mount_master: bool) -> io::Result<Output> {
        Command::new("su").args(su_args(script, mount_master)).output().map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(io::ErrorKind::NotFound, "root access unavailable: `su` binary not found")
            } else {
                io::Error::new(e.kind(), format!("failed to run su: {e}"))
            }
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

    fn su_mode(script: &str) -> io::Result<Output> {
        match MODE.load(Ordering::Relaxed) {
            MODE_MOUNT_MASTER => run_su(script, true),
            MODE_NSENTER => run_su(script, false),
            _ => {
                let out = run_su(script, true)?;
                let stderr = String::from_utf8_lossy(&out.stderr);
                if mount_master_unsupported(out.status.success(), &out.stdout, &stderr) {
                    MODE.store(MODE_NSENTER, Ordering::Relaxed);
                    run_su(script, false)
                } else {
                    MODE.store(MODE_MOUNT_MASTER, Ordering::Relaxed);
                    Ok(out)
                }
            }
        }
    }

    fn su_ok(script: &str) -> io::Result<Output> {
        let out = su(script)?;
        if out.status.success() {
            Ok(out)
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(io::Error::new(
                io::ErrorKind::Other,
                format!("su command failed ({}): {}", out.status, err.trim()),
            ))
        }
    }

    impl Fs for RootFs {
        /// `NotFound` only when the file truly isn't there (see `read_script`).
        fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
            // A spawn error (NotFound when `su` is missing) is mapped to Other by
            // `read_result`: only the script's marker means the file isn't there.
            let run = su(&read_script(p)).map(|out| (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned()));
            read_result(run)
        }

        fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
            std::fs::create_dir_all(&self.tmp_dir)?;
            let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp = self.tmp_dir.join(format!("osrs-{n}.tmp"));
            let result = std::fs::write(&tmp, data).and_then(|_| su_ok(&write_script(&tmp, p)).map(|_| ()));
            let _ = std::fs::remove_file(&tmp);
            result
        }

        fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
            let out = su(&format!("stat -c '%s %Y' {}", q(p)))?;
            if !out.status.success() {
                return Ok(None);
            }
            parse_stat(&String::from_utf8_lossy(&out.stdout))
                .map(Some)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unexpected stat output"))
        }

        fn is_dir(&self, p: &Path) -> bool {
            su(&format!("test -d {}", q(p))).map(|o| o.status.success()).unwrap_or(false)
        }

        fn create_dir_all(&self, p: &Path) -> io::Result<()> {
            su_ok(&format!("mkdir -p {}", q(p))).map(|_| ())
        }

        fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
            if !path_str(p).starts_with("/data/") {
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
            let out = su_ok(&list_dir_script(p))?;
            Ok(parse_ls(&String::from_utf8_lossy(&out.stdout)))
        }

        fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
            if !plain_abs_path(p) {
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

        fn recheck_root(&self) {
            ROOT.store(ROOT_UNKNOWN, Ordering::Relaxed);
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
        let s = write_script(
            "/cache/osrs-1.tmp".as_ref(),
            "/data/user/0/x/Old School Runescape/entryswaps.dat".as_ref(),
        );
        assert_eq!(s, "cp '/cache/osrs-1.tmp' '/data/user/0/x/Old School Runescape/entryswaps.dat' && rm -f '/cache/osrs-1.tmp'");
    }
    #[test]
    fn rootfs_list_dir_script_quotes_path() {
        let s = list_dir_script("/data/user/0/x/Old School Runescape/users".as_ref());
        assert_eq!(s, "ls -1A '/data/user/0/x/Old School Runescape/users'");
        assert_eq!(list_dir_script("/a/it's".as_ref()), r"ls -1A '/a/it'\''s'");
        // Run through su the same way as every other command.
        assert_eq!(su_args(&s, true)[2], s);
    }
    #[test]
    fn rootfs_remove_script_quotes_path() {
        let s = remove_dir_script("/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/5555555555555555555".as_ref());
        assert_eq!(s, "rm -rf -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/5555555555555555555'");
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
        assert_eq!(s, r"[ -e '/a b/it'\''s.txt' ] || { echo OSRS_NOT_FOUND >&2; exit 3; }; cat '/a b/it'\''s.txt'");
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
    #[test]
    fn parse_ls_lines() {
        assert_eq!(parse_ls("123\r\n456\n\nbad/name\n.hidden\n"), vec!["123", "456", ".hidden"]);
        assert!(parse_ls("").is_empty());
    }
    #[test]
    fn perms_script_uses_parent_owner() {
        let s = perms_script("/data/user/10/x/y z/f.dat".as_ref());
        assert!(s.starts_with("o=$(stat -c %u:%g '/data/user/10/x/y z') && chown \"$o\" '/data/user/10/x/y z/f.dat'"));
        assert!(s.contains("chmod 600 '/data/user/10/x/y z/f.dat'"));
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
    #[test]
    fn detects_unsupported_mount_master() {
        assert!(mount_master_unsupported(false, b"", "su: unrecognized option '--mount-master'\n"));
        assert!(mount_master_unsupported(false, b"", "Usage: su [options] [-] [user [argument...]]"));
        // A real command failure is not a flag problem.
        assert!(!mount_master_unsupported(false, b"", "cat: /x: No such file or directory"));
        assert!(!mount_master_unsupported(false, b"partial", "usage: cat"));
        assert!(!mount_master_unsupported(true, b"", "usage"));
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
