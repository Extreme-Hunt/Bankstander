//! Root (`su`) file access for Android.
//!
//! The script builders are plain functions so they can be tested on any platform. The
//! `Fs` implementation runs them in one root shell per job ([`crate::rootshell`]); it
//! builds everywhere, so it can be tested with a plain `sh`, but only Android uses it.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

use crate::fs::{Entry, EntryKind, FileInfo, Fs};
use crate::report::log_safe;
use crate::rootshell::{command_line, init_line, is_init_failure, new_marker, CmdOut, Session, Spawned};

/// The trivial command run through `su` to check that root works.
const ROOT_PROBE: &str = "true";

/// Marker printed by `perms_script` (on stdout) and `write_script` (on stderr) when chown
/// fails.
const CHOWN_FAILED: &str = "OSRS_CHOWN_FAILED";

/// Printed (on stderr) by every script that finds a symlink where it would work; the
/// script then stops (exit 4) without touching anything.
pub const SYMLINK: &str = "OSRS_SYMLINK";

pub use crate::rootshell::sh_quote;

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
fn shell_path(p: &Path) -> std::io::Result<&str> {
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
fn no_symlinks(p: &str) -> String {
    let checked = no_symlinks_args(p);
    if checked.is_empty() {
        return String::new();
    }
    format!("for x in {checked}; do [ -L \"$x\" ] && {{ echo {SYMLINK} >&2; exit 4; }}; done; ")
}

/// The paths [`no_symlinks`] checks for `p`, quoted, separated by spaces: `p` and each
/// folder above it below the system's own.
fn no_symlinks_args(p: &str) -> String {
    let names: Vec<&str> = p.split('/').collect();
    let checked: Vec<String> = (SYSTEM_DEPTH + 2..=names.len()).map(|i| sh_quote(&names[..i].join("/"))).collect();
    checked.join(" ")
}

/// Checks many paths in one script, as [`info_script`] checks one, with one `stat` for
/// all those that are there. Each path `i` first gets its own symlink check (as in
/// [`no_symlinks`], builtins only): a link prints `<i> L`. One that isn't there (`[ -e ]`)
/// is checked alone, as `missing_check` does: `<i> M` only when `stat` says "No such file
/// or directory", else `<i> E <stat's words>`. Every other path goes to one
/// `stat -c '%s %Y %n'`, which prints `<size> <mtime> <path>` for each (see
/// [`parse_stat_many`]).
fn stat_many_script(paths: &[PathBuf]) -> String {
    let mut s = String::from(
        "__osrs_c() { i=$1; shift; for x in \"$@\"; do [ -L \"$x\" ] && { echo \"$i L\"; return 1; }; done; return 0; }; \
         __osrs_m() { [ -e \"$2\" ] && return 0; e=$(stat -c %F -- \"$2\" 2>&1 >/dev/null) && return 0; \
         case \"$e\" in *'No such file or directory'*) echo \"$1 M\";; *) echo \"$1 E $e\";; esac; return 1; }; set --; ",
    );
    for (i, p) in paths.iter().enumerate() {
        let p = path_str(p);
        let q = sh_quote(&p);
        let chain = no_symlinks_args(&p);
        s += &format!("__osrs_c {i} {chain} && __osrs_m {i} {q} && set -- \"$@\" {q}; ");
    }
    s += "[ $# -eq 0 ] || stat -c '%s %Y %n' -- \"$@\" || true";
    s
}

/// What `stat_many_script` printed, for each of `paths` in order: `None` only for a path it
/// said is missing (`M`); a link it refused, a check that failed, or a path it didn't
/// answer for is an error. `success`: the command itself ran (not refused by `su`).
fn parse_stat_many(paths: &[PathBuf], success: bool, stdout: &[u8], stderr: &str) -> Vec<std::io::Result<Option<FileInfo>>> {
    let failed = || su_failure("su stat failed", stdout, stderr);
    if !success {
        return paths.iter().map(|_| Err(failed())).collect();
    }
    let out = String::from_utf8_lossy(stdout);
    let mut said: std::collections::HashMap<usize, std::io::Result<Option<FileInfo>>> = std::collections::HashMap::new();
    let mut found: std::collections::HashMap<&str, FileInfo> = std::collections::HashMap::new();
    for line in out.lines() {
        let mut it = line.splitn(3, ' ');
        let (Some(a), Some(b)) = (it.next(), it.next()) else { continue };
        let rest = it.next();
        match (a.parse::<usize>(), b) {
            (Ok(i), "L") => {
                said.insert(i, Err(su_failure("su stat failed", b"", SYMLINK)));
            }
            (Ok(i), "M") => {
                said.insert(i, Ok(None));
            }
            (Ok(i), "E") => {
                said.insert(i, Err(su_failure("su stat failed", b"", rest.unwrap_or_default())));
            }
            _ => {
                if let (Some(info), Some(name)) = (parse_stat(&format!("{a} {b}")), rest) {
                    found.insert(name, info);
                }
            }
        }
    }
    paths
        .iter()
        .enumerate()
        .map(|(i, p)| match said.remove(&i) {
            Some(r) => r,
            None => match found.get(path_str(p).as_str()) {
                Some(info) => Ok(Some(info.clone())),
                None => Err(failed()),
            },
        })
        .collect()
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
/// - written to `<dst>.osrs-tmp.<pid>` in the same folder, `<pid>` the shell's own (`$$`):
///   a stale one of this shell's is removed first, and the new one is created private
///   (umask 077, so mode 600) with `set -C`. Another shell's (one stuck in a write that
///   timed out) is never touched, so it can't rename this write's half-written file over
///   `dst`; one in a backup set's temporary folder goes with that folder (see
///   `backup::write_set`);
/// - checked to be a plain file, not a link, before anything else touches it;
/// - in app data, given its folder's owner and the SELinux context `restorecon` gives it
///   (else its folder's) before it is visible, whether or not `dst` exists: as the old
///   `perms_script` did after the write, so a game file with the wrong owner or label
///   (from a root file manager or a restore by hand) is repaired, not copied. There is no `chmod` on the temporary name: it is 600 from the
///   start (the umask), and the rename keeps that, so the file needs no `fix_app_perms`
///   after;
/// - flushed to storage, then renamed over `dst` (atomic on one filesystem). This is the
///   fallback flush, `sync` (see [`write_script_with`] for the per-file one);
/// - then its folder flushed too, which is what commits the rename (on f2fs, else only at
///   the next checkpoint: a power loss could bring the old file back). The file is in
///   place by then, so a folder flush that fails is said ([`DIR_UNSYNCED`]), not an error.
///
/// Any failure removes the temporary file and stops with `dst` untouched.
///
/// Known residual: mksh's `set -C` refuses an existing regular file, but it opens an
/// existing non-regular one (a device, a FIFO, or a link to one) put at the temporary name
/// between the `rm -f` and the `cat`. Then the bytes go there. The plain-file check
/// stops the file from being used after that, but the bytes are already written. This
/// needs a process running as the game's uid with exact timing (see [`no_symlinks`]).
#[cfg(test)]
fn write_script(staged: &Path, dst: &Path) -> String {
    write_script_with(staged, dst, Some(Flush::Global))
}

/// How a write makes its temporary file durable before the rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flush {
    /// The per-file flush [`flush_cmd`] `i`: only that file is written out.
    File(usize),
    /// `sync -- FILE`, else a plain `sync`. Android's `sync` (toybox) takes no file: it
    /// writes out every dirty page of the device (an f2fs checkpoint), 30 ms to seconds.
    Global,
}

/// How many per-file flushes [`flush_cmd`] knows.
const FLUSHES: usize = 5;

/// The per-file flushes [`flush_cmd`] `0..DIR_FLUSHES` (the `fsync`s, which open a path
/// read-only) flush a folder as well; `dd` can't.
const DIR_FLUSHES: usize = 4;

/// Said on stdout by a write whose folder flush after the rename failed.
const DIR_UNSYNCED: &str = "OSRS_DIR_UNSYNCED";

/// Per-file flush `i` of `file` (shell-quoted): toybox's or busybox's `fsync` on the
/// `PATH`, the root managers' busybox (KernelSU, Magisk, APatch), or `dd` rewriting the
/// file in place with `conv=fsync`. Each calls `fsync(2)` on that file only.
fn flush_cmd(i: usize, file: &str) -> Option<String> {
    Some(match i {
        0 => format!("fsync -- {file}"),
        1 => format!("/data/adb/ksu/bin/busybox fsync -- {file}"),
        2 => format!("/data/adb/magisk/busybox fsync -- {file}"),
        3 => format!("/data/adb/ap/bin/busybox fsync -- {file}"),
        4 => format!("dd if={file} of={file} conv=notrunc,fsync bs=65536"),
        _ => return None,
    })
}

/// What a write that probed the flush (see [`write_script_with`]) found: the line
/// `OSRS_FSYNC=<i>` or `OSRS_FSYNC=none` on its stdout.
fn parse_flush(stdout: &[u8]) -> Flush {
    let out = String::from_utf8_lossy(stdout);
    out.lines()
        .find_map(|l| l.trim().strip_prefix("OSRS_FSYNC="))
        .and_then(|i| i.parse::<usize>().ok())
        .filter(|i| *i < FLUSHES)
        .map_or(Flush::Global, Flush::File)
}

/// `write_script` with the flush `flush`. A per-file flush that fails falls back to
/// `sync`. `None` (not known yet for this shell): each per-file flush is tried on the
/// temporary file in turn, and the first that succeeds on it and fails on a path that
/// can't exist (`$t/x`, under a plain file: a command that ignores its file, as toybox's
/// `sync` does, succeeds there) has flushed it and is said on stdout
/// (`OSRS_FSYNC=<i>`, see [`parse_flush`]); if none does, `sync` (`OSRS_FSYNC=none`).
fn write_script_with(staged: &Path, dst: &Path, flush: Option<Flush>) -> String {
    let d = path_str(dst);
    let dir = d.rsplit_once('/').map(|(dir, _)| if dir.is_empty() { "/" } else { dir }).unwrap_or("/");
    let mut s = no_symlinks(&d);
    s += &format!(
        "d={}; t={}.$$; f() {{ rm -f -- \"$t\"; exit 1; }}; rm -f -- \"$t\" || f; ( umask 077; set -C; cat -- {} > \"$t\" ) || f; {{ [ -L \"$t\" ] || [ ! -f \"$t\" ]; }} && f; ",
        sh_quote(&d),
        sh_quote(&format!("{d}{}", crate::fs::TMP_SUFFIX)),
        q(staged)
    );
    if in_app_data(&d) {
        s += &format!(
            "o=$(stat -c %u:%g -- {dir}) || f; \
             chown -h -- \"$o\" \"$t\" || {{ echo {CHOWN_FAILED} >&2; f; }}; \
             restorecon -- \"$t\" 2>/dev/null || {{ c=$(stat -c %C -- {dir} 2>/dev/null) && chcon -h -- \"$c\" \"$t\" 2>/dev/null; }}; ",
            dir = sh_quote(dir)
        );
    }
    let global = "sync -- \"$t\" 2>/dev/null || sync";
    match flush {
        Some(Flush::Global) => s += &format!("{global}; "),
        Some(Flush::File(i)) => match flush_cmd(i, "\"$t\"") {
            Some(cmd) => s += &format!("{cmd} >/dev/null 2>&1 || sync; "),
            None => s += &format!("{global}; "),
        },
        None => {
            for i in 0..FLUSHES {
                s += &format!("__osrs_m{i}() {{ {}; }}; ", flush_cmd(i, "\"$1\"").unwrap_or_default());
            }
            let all: Vec<String> = (0..FLUSHES).map(|i| i.to_string()).collect();
            s += &format!(
                "__osrs_ok=; for __osrs_i in {}; do \"__osrs_m$__osrs_i\" \"$t\" >/dev/null 2>&1 && ! \"__osrs_m$__osrs_i\" \"$t/x\" >/dev/null 2>&1 \
                 && {{ echo OSRS_FSYNC=$__osrs_i; __osrs_ok=1; break; }}; done; \
                 [ -n \"$__osrs_ok\" ] || {{ {global}; echo OSRS_FSYNC=none; }}; ",
                all.join(" ")
            );
        }
    }
    s += "mv -f -- \"$t\" \"$d\" || f; ";
    // The folder: with the write's own flush if it is an `fsync`, else `sync`.
    let dir = sh_quote(dir);
    let global = format!("sync -- {dir} 2>/dev/null || sync");
    let dir_flush = match flush {
        Some(_) => folder_flush(flush, &dir),
        None => format!(
            "if [ -n \"$__osrs_ok\" ] && [ \"$__osrs_i\" -lt {DIR_FLUSHES} ]; then \"__osrs_m$__osrs_i\" {dir} >/dev/null 2>&1 || sync; else {global}; fi"
        ),
    };
    s += &format!("{{ {dir_flush}; }} || echo {DIR_UNSYNCED}");
    s
}

/// Makes folder `p` and any missing folders above it.
fn mkdir_script(p: &Path) -> String {
    format!("{}mkdir -p -- {}", guard(p), q(p))
}

/// Printed (on stderr) by `is_dir_script` when `p` is there but not a folder.
const NOT_A_DIR: &str = "OSRS_NOT_A_DIR";

/// Succeeds if `p` is a folder (and not a link to one). If it is missing, or there but
/// not a folder, it says so ([`NOT_FOUND`], [`NOT_A_DIR`]) and fails; any other failure
/// of the `stat` (see `missing_check`) is an error, never "not a folder".
fn is_dir_script(p: &Path) -> String {
    let g = guard(p);
    let p = q(p);
    format!("{g}{}test -d {p} || {{ echo {NOT_A_DIR} >&2; exit 5; }}", missing_check(&p))
}

/// The result of running `is_dir_script`: `false` only when the script said `p` is
/// missing or not a folder; any other failure (su refused, stat failed) is an error.
fn interpret_is_dir(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<bool> {
    let said = |marker: &str| stderr.lines().any(|l| l.trim() == marker) || String::from_utf8_lossy(stdout).trim() == marker;
    if success {
        Ok(true)
    } else if said_not_found(stdout, stderr) || said(NOT_A_DIR) {
        Ok(false)
    } else {
        Err(su_failure("su stat failed", stdout, stderr))
    }
}

/// Starts every message about a root command that failed, so the person sees it is the
/// root side (the details follow).
const ROOT_FAILED: &str = "Root access failed: ";

/// Why a root script failed: a symlink it refused (the marker on stderr, or on stdout for
/// an `su` that merges the two), or `what` and its stderr.
pub fn su_failure(what: &str, stdout: &[u8], stderr: &str) -> std::io::Error {
    let marked = |text: &str| text.lines().any(|l| l.trim() == SYMLINK);
    if marked(stderr) || marked(&String::from_utf8_lossy(stdout)) {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing to follow a symlink in the game or sync folder")
    } else {
        std::io::Error::other(format!("{ROOT_FAILED}{what}: {}", stderr.trim()))
    }
}

/// Printed (on stderr) by `read_script` when the file isn't there.
const NOT_FOUND: &str = "OSRS_NOT_FOUND";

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
fn read_script(p: &Path) -> String {
    let g = guard(p);
    let p = q(p);
    format!("{g}{}cat -- {p}", missing_check(&p))
}

/// The result of running `read_script`: the file, `NotFound` only when the script said
/// so (on stderr, or on stdout for an `su` that merges the two), any other failure (su
/// refused, cat failed) an error of another kind.
fn interpret_read(success: bool, stdout: Vec<u8>, stderr: &str) -> std::io::Result<Vec<u8>> {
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
fn read_result(run: std::io::Result<(bool, Vec<u8>, String)>) -> std::io::Result<Vec<u8>> {
    match run {
        Ok((success, stdout, stderr)) => interpret_read(success, stdout, &stderr),
        Err(e) => Err(std::io::Error::other(format!("{ROOT_FAILED}su read failed: {e}"))),
    }
}

/// Removes folder `p` and everything in it.
fn remove_dir_script(p: &Path) -> String {
    format!("{}rm -rf -- {}", guard(p), q(p))
}

/// Removes the plain file `p`: refused (exit 1) unless it is a regular file and not a
/// link, checked in the same script as the `rm`.
fn remove_file_script(p: &Path) -> String {
    let f = q(p);
    format!("{}{{ [ -f {f} ] && [ ! -L {f} ]; }} || {{ echo 'not a plain file' >&2; exit 1; }}; rm -f -- {f}", guard(p))
}

/// The most paths one `remove_files` command removes: each command has its own timeout.
const REMOVE_CHUNK_PATHS: usize = 64;
/// The most bytes of one `remove_files` script: per-call `su` takes it as one argument,
/// which Linux caps at 128 KiB (about 0.8 KB a path).
const REMOVE_CHUNK_BYTES: usize = 32 * 1024;

/// The prefix of every `remove_files` script.
const REMOVE_PREFIX: &str = "set -f; ";

/// Removes the empty folder `p` (`rmdir`, which refuses one with anything in it): refused
/// (exit 1) unless it is a folder and not a link, checked in the same script.
fn remove_empty_dir_script(p: &Path) -> String {
    let f = q(p);
    format!("{}{{ [ -d {f} ] && [ ! -L {f} ]; }} || {{ echo 'not a folder' >&2; exit 1; }}; rmdir -- {f}", guard(p))
}

/// Removes one path as `script` (one path's removal script) does, the `i`th of its
/// script: in a subshell of its own (its refusal or failure is its alone), printing `<i>
/// O` when it went or `<i> E <its error words>` when not (see [`parse_remove_files`]).
fn remove_one_piece(i: usize, p: &Path, script: fn(&Path) -> String) -> String {
    format!("if e=$( {{ {}; }} 2>&1 >/dev/null ); then echo '{i} O'; else echo '{i} E' $e; fi; ", script(p))
}

/// Removes each of `paths` as [`remove_file_script`] does, in chunks (see
/// [`remove_scripts`]).
#[cfg(test)]
fn remove_files_scripts(paths: &[PathBuf]) -> Vec<(usize, String)> {
    remove_scripts(paths, remove_file_script)
}

/// Removes each of `paths` with `script`, in scripts of at most [`REMOVE_CHUNK_PATHS`]
/// paths and [`REMOVE_CHUNK_BYTES`] bytes (a path too long for that goes alone), in order:
/// each chunk's paths counted and its script, numbering them from 0 (see
/// [`remove_one_piece`]). Globbing is off, so an error's words are printed as they are.
fn remove_scripts(paths: &[PathBuf], script: fn(&Path) -> String) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut cur = (0, String::from(REMOVE_PREFIX));
    for p in paths {
        let mut piece = remove_one_piece(cur.0, p, script);
        if cur.0 > 0 && (cur.0 == REMOVE_CHUNK_PATHS || cur.1.len() + piece.len() > REMOVE_CHUNK_BYTES) {
            out.push(std::mem::replace(&mut cur, (0, String::from(REMOVE_PREFIX))));
            piece = remove_one_piece(0, p, script);
        }
        cur.1 += &piece;
        cur.0 += 1;
    }
    if cur.0 > 0 {
        out.push(cur);
    }
    out
}

/// What a `remove_scripts` script printed, for each of its `paths` in order: `Ok` only for a path
/// it said went; a refusal (a link: the symlink error), a failure, or no answer is an
/// error. `success`: the command itself ran (not refused by `su`).
fn parse_remove_files(paths: &[PathBuf], success: bool, stdout: &[u8], stderr: &str) -> Vec<std::io::Result<()>> {
    let failed = || su_failure("su rm failed", stdout, stderr);
    if !success {
        return paths.iter().map(|_| Err(failed())).collect();
    }
    let out = String::from_utf8_lossy(stdout);
    let mut said: std::collections::HashMap<usize, std::io::Result<()>> = std::collections::HashMap::new();
    for line in out.lines() {
        let mut it = line.splitn(3, ' ');
        let (Some(Ok(i)), Some(what)) = (it.next().map(str::parse::<usize>), it.next()) else { continue };
        match what {
            "O" => said.insert(i, Ok(())),
            "E" => said.insert(i, Err(su_failure("su rm failed", b"", it.next().unwrap_or_default()))),
            _ => None,
        };
    }
    (0..paths.len()).map(|i| said.remove(&i).unwrap_or_else(|| Err(std::io::Error::other("su rm: no answer")))).collect()
}

/// Whether the game runs: `pidof` exits 0 if so, 1 if not (see [`interpret_pidof`]).
const GAME_RUNNING_SCRIPT: &str = "pidof com.jagex.oldscape.android";

/// Force-stops the game on every profile (u0 and u10), like Force stop in app info.
fn stop_game_script() -> String {
    "am force-stop --user all com.jagex.oldscape.android".to_string()
}

/// Whether `p` is a plain absolute path: `/` then non-empty names, none `.` or `..`.
/// Nothing else is handed to `rm -rf`.
fn plain_abs_path(p: &Path) -> bool {
    let s = path_str(p);
    let Some(rest) = s.strip_prefix('/') else { return false };
    rest.split('/').all(|n| !n.is_empty() && n != "." && n != "..")
}

/// Lists `dir`, one name per line, hidden names included, `.` and `..` left out.
fn list_dir_script(dir: &Path) -> String {
    format!("{}ls -1A -- {}", guard(dir), q(dir))
}

/// The names in `ls -1A` output. Empty lines and anything holding a `/` are dropped;
/// a name holding a newline comes out as two lines, which account discovery then
/// skips as not a decimal id.
fn parse_ls(out: &str) -> Vec<String> {
    out.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.is_empty() && !l.contains('/'))
        .map(str::to_string)
        .collect()
}

/// Lists folder `dir` in one script, hidden names included, `.` and `..` left out. Each
/// of the three name patterns (`*`, `.[!.]*`, `..?*`) that matches is one group, handled
/// with no per-file shell loop (linear in the number of entries): one `printf` prints its
/// names, each as `<name>/` and a newline, then an empty record (`/` and a newline); one
/// `stat -c '%F|%s'` then prints a line `<type>|<size>` per name, in the same order
/// (`stat` doesn't follow a link: a symlink says so). A name can't hold a `/`, so a name
/// with a newline can't break a record (see [`parse_entries`]). A missing `dir` says
/// [`NOT_FOUND`] (see `missing_check`); `dir` not a folder, or an entry `stat` can't
/// check, fails the script: an error, never an entry left out. Each call gets its pattern
/// first: a pattern that matches nothing stays as itself, the one argument left out
/// (when nothing by that name exists); a lone entry under another name always goes to
/// `stat`, so one whose check fails is an error too.
///
/// Builtins used: `cd`, `[`, `shift`, `return`, `exit`, a shell function (its own `$@`, so the
/// names are never copied per file); external (toybox on the phone): `stat` and `printf`,
/// at most three of each per listing.
fn list_entries_script(dir: &Path) -> String {
    let g = guard(dir);
    let d = q(dir);
    format!(
        "{g}{}cd -- {d} || exit 1; {}\
         __osrs_ls() {{ p=$1; shift; if [ $# -eq 1 ] && [ \"$1\" = \"$p\" ] && [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then return 0; fi; \
         __osrs_ch '%s/\\n' \"$@\"; }}; \
         __osrs_ls '*' * && __osrs_ls '.[!.]*' .[!.]* && __osrs_ls '..?*' ..?*",
        missing_check(&d),
        chunked_groups()
    )
}

/// The most names one external `printf` or `stat` of a listing gets: a folder of any
/// size never makes a command line too long (`ARG_MAX`).
const LIST_CHUNK: usize = 256;

/// The listings' shell functions: `__osrs_gr FORMAT NAME…` prints a group (each name as
/// FORMAT says, an empty record, then a `stat` line per name; one `printf` and one `stat`
/// for the group), and `__osrs_ch FORMAT NAME…` prints the names as groups of at most
/// [`LIST_CHUNK`]: the first ones handed on by reference (`"${1}" "${2}" …` built with
/// builtins and `eval`ed, never a name in the `eval`), then `shift`ed off.
fn chunked_groups() -> String {
    format!(
        "__osrs_gr() {{ __osrs_f=$1; shift; printf \"$__osrs_f\" \"$@\" '' && LC_ALL=C stat -c '%F|%s' -- \"$@\"; }}; \
         __osrs_ch() {{ __osrs_g=$1; shift; while [ $# -gt {LIST_CHUNK} ]; do __osrs_r=; __osrs_i=0; \
         while [ $__osrs_i -lt {LIST_CHUNK} ]; do __osrs_i=$((__osrs_i+1)); __osrs_r=\"$__osrs_r \\\"\\${{$__osrs_i}}\\\"\"; done; \
         eval \"__osrs_gr \\\"\\$__osrs_g\\\" $__osrs_r\" || return 1; shift {LIST_CHUNK}; done; __osrs_gr \"$__osrs_g\" \"$@\"; }}; "
    )
}

/// Lists folder `dir` and each folder in it in one script: the folder's own entries as
/// [`list_entries_script`] prints them, then `//` and a newline, then the entries of its
/// folders, hidden ones included, as `<folder>/<name>` records ending in `//` and a
/// newline (neither part can hold a `/`, so a newline in a name stays in it), in groups
/// as before, one `stat` per group (it never follows the entry itself; a link to a folder
/// is listed through, and its entries are left out by [`parse_entries_deep`]). Each of
/// the nine `<folder pattern>/<name pattern>` pairs is one group: no per-folder or
/// per-file loop, so an account's backups, one folder per set, list in one root command
/// with at most twelve `stat`s.
fn list_entries_deep_script(dir: &Path) -> String {
    const PATTERNS: [&str; 3] = ["*", ".[!.]*", "..?*"];
    let deep: Vec<String> = PATTERNS.iter().flat_map(|d| PATTERNS.iter().map(move |n| format!("__osrs_ld '{d}/{n}' {d}/{n}"))).collect();
    format!(
        "{} && __osrs_ld() {{ p=$1; shift; if [ $# -eq 1 ] && [ \"$1\" = \"$p\" ] && [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then return 0; fi; \
         __osrs_ch '%s//\\n' \"$@\"; }} && printf '//\\n' && {}",
        list_entries_script(dir),
        deep.join(" && ")
    )
}

/// The entries in `list_entries_deep_script` output (see there): each of the folder's
/// own entries, a folder with its entries (none for anything else; the entries of a link
/// to a folder are left out). Unexpected output is an `InvalidData` error.
fn parse_entries_deep(out: &[u8]) -> std::io::Result<Vec<(Entry, Vec<Entry>)>> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected listing output");
    let mut rest = out;
    let top = parse_groups(&mut rest, b"/\n", true)?;
    rest = rest.strip_prefix(b"//\n").ok_or_else(bad)?;
    let deep = parse_groups(&mut rest, b"//\n", false)?;
    let mut kids: std::collections::HashMap<String, Vec<Entry>> = std::collections::HashMap::new();
    for mut e in deep {
        let (dir, name) = e.name.split_once('/').ok_or_else(bad)?;
        let dir = dir.to_string();
        e.name = name.to_string();
        kids.entry(dir).or_default().push(e);
    }
    Ok(top
        .into_iter()
        .map(|e| {
            let k = if e.kind == EntryKind::Dir { kids.remove(&e.name).unwrap_or_default() } else { Vec::new() };
            (e, k)
        })
        .collect())
}

/// The result of running `list_entries_deep_script`, as [`interpret_list_entries`].
fn interpret_list_entries_deep(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<Vec<(Entry, Vec<Entry>)>> {
    if success {
        parse_entries_deep(stdout)
    } else if said_not_found(stdout, stderr) {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such folder"))
    } else {
        Err(su_failure("su listing failed", stdout, stderr))
    }
}

/// What a taken name makes [`rename_dir_script`] say.
const EXISTS: &str = "OSRS_EXISTS";

/// Renames folder `from` to `to` (`mv`, one rename on one filesystem): refused unless
/// `from` is a folder and not a link, and with [`EXISTS`] when anything is at `to`
/// (else `mv` would move `from` into a folder there). First `from` is marked complete
/// (an empty [`crate::fs::SET_COMPLETE`], never through a link: one there is refused with
/// [`SYMLINK`], as every script refuses one) and flushed, so the mark
/// is never durable before the files it vouches for. With `origin`, an empty
/// `.origin-<origin>` ([`crate::fs::ORIGIN_PREFIX`]) is made just before the mark, in the
/// same subshell and under the same refusal of a link: no command of its own. Then the folder of `to` is flushed
/// ([`folder_flush`] with the shell's `flush`), so the rename is durable before it is
/// reported done: a backup set is never only in its temporary folder once the game file
/// it backs up is written over. A flush that fails after the rename says
/// [`DIR_UNSYNCED`], as a write's does.
fn rename_dir_script(from: &Path, to: &Path, origin: Option<&str>, flush: Option<Flush>) -> String {
    let (f, t) = (q(from), q(to));
    let to_s = path_str(to);
    let dir = to_s.rsplit_once('/').map(|(dir, _)| if dir.is_empty() { "/" } else { dir }).unwrap_or("/");
    let m = sh_quote(&format!("{}/{}", path_str(from), crate::fs::SET_COMPLETE));
    let (no_link, make) = match origin {
        Some(o) => {
            let o = sh_quote(&format!("{}/{}{o}", path_str(from), crate::fs::ORIGIN_PREFIX));
            (format!("[ -L {o} ] && {{ echo {SYMLINK} >&2; exit 4; }}; "), format!(": > {o} && "))
        }
        None => (String::new(), String::new()),
    };
    format!(
        "{}{}if [ ! -d {f} ] || [ -L {f} ]; then echo 'not a folder' >&2; exit 1; fi; \
         if [ -e {t} ] || [ -L {t} ]; then echo {EXISTS} >&2; exit 1; fi; \
         {no_link}[ -L {m} ] && {{ echo {SYMLINK} >&2; exit 4; }}; ( umask 077; {make}: > {m} ) || exit 1; {{ {}; }} || exit 1; \
         mv -- {f} {t} || exit 1; {{ {}; }} || echo {DIR_UNSYNCED}",
        guard(from),
        guard(to),
        folder_flush(flush, &f),
        folder_flush(flush, &sh_quote(dir))
    )
}

/// The flush of folder `dir` (shell-quoted) after a rename in it: the shell's per-file
/// flush when it is an `fsync` (which flushes a folder too), else `sync -- dir`, else a
/// plain `sync`.
fn folder_flush(flush: Option<Flush>, dir: &str) -> String {
    match flush {
        Some(Flush::File(i)) if i < DIR_FLUSHES => format!("{} >/dev/null 2>&1 || sync", flush_cmd(i, dir).unwrap_or_default()),
        _ => format!("sync -- {dir} 2>/dev/null || sync"),
    }
}

/// Makes folder `p` only if nothing is there: a plain `mkdir`, which fails when anything
/// is (one claim, never two); then [`EXISTS`] when that is why, [`NOT_FOUND`] when its
/// folder is missing.
fn create_dir_script(p: &Path) -> String {
    let d = q(p);
    let s = path_str(p);
    let parent = s.rsplit_once('/').map(|(dir, _)| if dir.is_empty() { "/" } else { dir }).unwrap_or("/");
    format!(
        "{}mkdir -- {d} 2>/dev/null || {{ if [ -e {d} ] || [ -L {d} ]; then echo {EXISTS} >&2; elif [ ! -d {par} ]; then echo {NOT_FOUND} >&2; else echo 'mkdir failed' >&2; fi; exit 1; }}",
        guard(p),
        par = sh_quote(parent)
    )
}

/// The result of running `create_dir_script`.
fn interpret_create_dir(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<()> {
    let said = |m: &str| stderr.lines().chain(String::from_utf8_lossy(stdout).lines()).any(|l| l.trim() == m);
    if success {
        Ok(())
    } else if said(EXISTS) {
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "something by that name is there"))
    } else if said(NOT_FOUND) {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "its folder is missing"))
    } else {
        Err(su_failure("su mkdir failed", stdout, stderr))
    }
}

/// The result of running `rename_dir_script`: `AlreadyExists` only when it said so.
fn interpret_rename(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<()> {
    if success {
        Ok(())
    } else if stderr.lines().chain(String::from_utf8_lossy(stdout).lines()).any(|l| l.trim() == EXISTS) {
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "a folder by that name is there"))
    } else {
        Err(su_failure("su mv failed", stdout, stderr))
    }
}

/// The entries in `list_entries_script` output: groups of name records, each ending in
/// `/` and a newline (which a name can't hold, so a newline in a name stays in it), closed
/// by an empty record, then one `<stat %F>|<size>` line per name, in order. A regular
/// file is a file, a directory a folder, anything else (a symlink, a device) `Other`;
/// only a file keeps its size. A name that isn't UTF-8 is left out (it can't be an
/// account id or one of our files, as in `LocalFs`); anything else unexpected (a group
/// cut short, a line too few) is an `InvalidData` error.
fn parse_entries(out: &[u8]) -> std::io::Result<Vec<Entry>> {
    let mut rest = out;
    parse_groups(&mut rest, b"/\n", false)
}

/// The groups at the start of `rest` (see [`parse_entries`]), their records ending in
/// `end`: all of it, or with `stop`, up to a line `//` (which no group starts with).
fn parse_groups(rest: &mut &[u8], end_mark: &[u8], stop: bool) -> std::io::Result<Vec<Entry>> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected listing output");
    let mut entries = Vec::new();
    while !rest.is_empty() && !(stop && rest.starts_with(b"//\n")) {
        let mut names = Vec::new();
        loop {
            let end = rest.windows(end_mark.len()).position(|w| w == end_mark).ok_or_else(bad)?;
            let name = &rest[..end];
            *rest = &rest[end + end_mark.len()..];
            if name.is_empty() {
                break;
            }
            names.push(name);
        }
        if names.is_empty() {
            return Err(bad());
        }
        for name in names {
            let end = rest.iter().position(|&b| b == b'\n').ok_or_else(bad)?;
            let line = std::str::from_utf8(&rest[..end]).map_err(|_| bad())?;
            *rest = &rest[end + 1..];
            let (kind, size) = line.rsplit_once('|').ok_or_else(bad)?;
            if size.is_empty() || !size.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            let size: u64 = size.parse().map_err(|_| bad())?;
            let (kind, size) = match kind {
                // GNU stat says "regular empty file" for an empty one.
                "regular file" | "regular empty file" => (EntryKind::File, size),
                "directory" => (EntryKind::Dir, 0),
                "" => return Err(bad()),
                _ => (EntryKind::Other, 0),
            };
            if let Ok(name) = String::from_utf8(name.to_vec()) {
                entries.push(Entry { name, kind, size });
            }
        }
    }
    Ok(entries)
}

/// The result of running `list_entries_script`: `NotFound` only when the script said the
/// folder is missing; any other failure (su refused, a check or `stat` failed, a symlink
/// refused) is an error of another kind.
fn interpret_list_entries(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<Vec<Entry>> {
    if success {
        parse_entries(stdout)
    } else if said_not_found(stdout, stderr) {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such folder"))
    } else {
        Err(su_failure("su listing failed", stdout, stderr))
    }
}

/// Gives `dst` the owner of its parent directory, mode 600 and the right SELinux context.
/// Prints `CHOWN_FAILED` if chown fails; the rest still runs.
fn perms_script(dst: &Path) -> String {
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
fn info_script(p: &Path) -> String {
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
fn interpret_info(success: bool, stdout: &[u8], stderr: &str) -> std::io::Result<Option<FileInfo>> {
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
fn parse_stat(out: &str) -> Option<FileInfo> {
    let mut it = out.split_whitespace();
    let size = it.next()?.parse().ok()?;
    let secs: u64 = it.next()?.parse().ok()?;
    Some(FileInfo { size, modified: Some(UNIX_EPOCH + Duration::from_secs(secs)) })
}

/// Interprets `pidof` exit status: 0 running, 1 not running, anything else is an error
/// (missing `pidof`, denied `su`, killed), so callers fail safe.
fn interpret_pidof(code: Option<i32>, stderr: &str) -> std::io::Result<bool> {
    match code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        other => Err(std::io::Error::other(format!("{ROOT_FAILED}pidof check failed (exit {other:?}): {}", stderr.trim()))),
    }
}

/// How long one root command may take before its shell is killed and the command
/// reported as failed (and nothing runs until "Check again", see [`Hung`]). A hung root
/// daemon would otherwise block the app for good. A new shell first has
/// [`FIRST_ANSWER_WAIT`] to start; the timeout counts from when the command is sent.
///
/// Killing the `su` client may leave the root daemon's shell running the script. If it
/// finishes late, a write is still atomic (see [`write_script_with`]), and its backup was taken
/// before the write was started.
pub const SU_TIMEOUT: Duration = Duration::from_secs(30);

/// What `su` runs: a shell that reads one job's commands from stdin (see
/// [`crate::rootshell`]).
const ROOT_SHELL: &str = "sh";

/// How long a new root shell may take to say it is ready (its set-up ran), before any
/// command is sent to it. One that doesn't in that time never got its stdin (an `su` that
/// doesn't pass it on): no command ran, and root commands then run one `su` each, with
/// [`SU_TIMEOUT`]. Long enough for Magisk's grant prompt (10 s by default); while root is
/// not known to work yet a second shell gets this wait too (see `Shell::run_somehow`).
const FIRST_ANSWER_WAIT: Duration = Duration::from_secs(15);

/// Arguments for `su` that run `script` in the global mount namespace.
///
/// Android isolates app data per mount namespace, and `su` started from an app
/// inherits the app's namespace, where other apps' `/data/user/N` folders are hidden.
/// `mount_master` uses `su --mount-master` (Magisk, KernelSU); otherwise the script
/// is wrapped in `nsenter -t 1 -m` (init's namespace).
fn su_args(script: &str, mount_master: bool) -> Vec<String> {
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
const NS_PROBE: &str = "a=$(readlink /proc/self/ns/mnt); b=$(readlink /proc/1/ns/mnt); \
                            if [ -z \"$a\" ] || [ -z \"$b\" ]; then echo OSRS_UNKNOWN_NS; \
                            elif [ \"$a\" = \"$b\" ]; then echo OSRS_GLOBAL_NS; else echo OSRS_OTHER_NS; fi";

/// What [`NS_PROBE`] said through one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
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
fn ns_probe_result(stdout: &[u8]) -> Probe {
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
enum NsMode {
    MountMaster,
    Nsenter,
}

/// The decision from the probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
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
fn pick_mode(mount_master: Probe, nsenter: impl FnOnce() -> std::io::Result<Probe>) -> std::io::Result<Pick> {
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
struct Hung(AtomicBool);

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

/// What the process remembers about root access across jobs, until "Check again".
struct RootState {
    /// How `su` reaches the global namespace ([`pick_mode`]), also when su didn't answer
    /// (then each new shell asks once more, in `--mount-master` mode, and probes again
    /// if it answers).
    pick: Mutex<Option<Pick>>,
    /// Whether `su` works ([`ROOT_UNKNOWN`] until known); a command that succeeds shows
    /// it does.
    root: AtomicU8,
    /// Set by a root command that timed out.
    hung: Hung,
    /// Set when a root shell never said it was ready (see [`FIRST_ANSWER_WAIT`]): each
    /// command then runs as its own `su -c`.
    per_call: AtomicBool,
    /// How writes flush their file, once the first write found out (see
    /// [`write_script_with`]).
    flush: Mutex<Option<Flush>>,
}

const ROOT_UNKNOWN: u8 = 0;
const ROOT_OK: u8 = 1;
const ROOT_NONE: u8 = 2;

impl RootState {
    pub const fn new() -> RootState {
        RootState {
            pick: Mutex::new(None),
            root: AtomicU8::new(ROOT_UNKNOWN),
            hung: Hung(AtomicBool::new(false)),
            per_call: AtomicBool::new(false),
            flush: Mutex::new(None),
        }
    }

    fn flush(&self) -> Option<Flush> {
        *self.flush.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_flush(&self, f: Option<Flush>) {
        *self.flush.lock().unwrap_or_else(|e| e.into_inner()) = f;
    }

    fn pick(&self) -> Option<Pick> {
        *self.pick.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_pick(&self, p: Option<Pick>) {
        *self.pick.lock().unwrap_or_else(|e| e.into_inner()) = p;
    }

    fn per_call(&self) -> bool {
        self.per_call.load(Ordering::Relaxed)
    }

    /// Forgets everything ("Check again"): the next command tries a shell again.
    fn recheck(&self) {
        self.set_pick(None);
        self.root.store(ROOT_UNKNOWN, Ordering::Relaxed);
        self.hung.clear();
        self.per_call.store(false, Ordering::Relaxed);
        self.set_flush(None);
    }
}

impl Default for RootState {
    fn default() -> Self {
        RootState::new()
    }
}

/// The app's root state: one for the process.
static ROOT_STATE: RootState = RootState::new();

/// Starts `su` in a mode (see [`su_args`]): with `None`, a shell that reads commands from
/// stdin; with `Some(program)`, a shell that runs `program` and exits.
type Launcher = Box<dyn Fn(NsMode, Option<&str>) -> std::io::Result<Spawned> + Send + Sync>;

/// A new shell never said it was ready: it never got its stdin, and no command was sent.
#[derive(Debug)]
struct NoStdin;

impl std::fmt::Display for NoStdin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the root shell did not get its commands")
    }
}

impl std::error::Error for NoStdin {}

fn is_no_stdin(e: &std::io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.is::<NoStdin>())
}

/// The root shell of one job, started when the job first needs it.
struct Shell {
    launch: Launcher,
    state: &'static RootState,
    session: Option<Session>,
    timeout: Duration,
    /// How long a new shell may take to answer its first command ([`FIRST_ANSWER_WAIT`]).
    first_wait: Duration,
    /// Where the shell keeps command output (the app's scratch folder, which only the
    /// app and root can write).
    shell_tmp: String,
}

impl Shell {
    /// Runs `script` as root in the global mount namespace, in this job's shell (started
    /// if there is none), or as its own `su` when shells don't get their commands. After a
    /// timeout nothing runs until "Check again" (see [`Hung`]), and the next command after
    /// that starts a new shell. A command that succeeds shows root works.
    fn run(&mut self, script: &str) -> std::io::Result<CmdOut> {
        let state = self.state;
        let r = state.hung.guard(|| self.run_somehow(script));
        match &r {
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => state.root.store(ROOT_NONE, Ordering::Relaxed),
            Ok(out) if out.success() => state.root.store(ROOT_OK, Ordering::Relaxed),
            _ => {}
        }
        r
    }

    fn run_somehow(&mut self, script: &str) -> std::io::Result<CmdOut> {
        if !self.state.per_call() {
            // A2: while root is not known to work, the wait may have been the root
            // manager's grant prompt (Magisk's can be up to 60 s), not an `su` that
            // keeps stdin: one more shell is tried (granted by then, it answers at once)
            // before one `su` per command for the rest of the process.
            let tries = if self.state.root.load(Ordering::Relaxed) == ROOT_UNKNOWN { 2 } else { 1 };
            for _ in 0..tries {
                match self.run_in_session(script) {
                    Err(e) if is_no_stdin(&e) => self.session = None,
                    r => return r,
                }
            }
            if !self.state.per_call.swap(true, Ordering::Relaxed) {
                log::warn!("{}", log_safe(&format!("su's shell did not get its commands within {} s ({tries} tries): running one su per command", self.first_wait.as_secs_f32())));
            }
        }
        let mode = self.per_call_mode()?;
        self.exec(mode, script)
    }

    fn run_in_session(&mut self, script: &str) -> std::io::Result<CmdOut> {
        if self.session.is_none() {
            self.open()?;
        }
        let Some(mut s) = self.session.take() else { return Err(std::io::Error::other(format!("{ROOT_FAILED}no root shell"))) };
        let r = self.send(&mut s, script);
        // A shell that ended or was killed is done: the next command starts a new one.
        if r.is_ok() && !s.ended() {
            self.session = Some(s);
        }
        r
    }

    /// Runs `script` in `s`. Before a new shell's first command, it waits up to
    /// [`FIRST_ANSWER_WAIT`] for the shell to say it is ready; if it doesn't, the shell
    /// never got its stdin and the script was never sent: the error is [`NoStdin`] (not
    /// a timeout: nothing is latched). Once ready, every command has the full timeout.
    fn send(&self, s: &mut Session, script: &str) -> std::io::Result<CmdOut> {
        if !s.ready() {
            match s.wait_ready(self.first_wait) {
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => return Err(std::io::Error::other(NoStdin)),
                Err(e) => return Err(e),
                Ok(_) => {}
            }
        }
        s.run(script, self.timeout)
    }

    fn spawn(&self, mode: NsMode, program: Option<&str>) -> std::io::Result<Spawned> {
        (self.launch)(mode, program).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => std::io::Error::new(std::io::ErrorKind::NotFound, "root access unavailable: `su` binary not found"),
            _ => std::io::Error::new(e.kind(), format!("{ROOT_FAILED}failed to run su: {e}")),
        })
    }

    fn start(&self, mode: NsMode) -> std::io::Result<Session> {
        Ok(Session::start(self.spawn(mode, None)?, &self.shell_tmp))
    }

    /// Runs `script` as its own `su -c` in `mode`, framed as in a shell, with the full
    /// timeout.
    fn exec(&self, mode: NsMode, script: &str) -> std::io::Result<CmdOut> {
        let marker = new_marker();
        let program = format!("{}{}", init_line(&self.shell_tmp, &marker), command_line(script, &marker));
        Session::oneshot(self.spawn(mode, Some(&program))?, marker).answer(self.timeout)
    }

    /// The pick, by the same rules as for shells ([`Shell::open`]), probing with one `su`
    /// per probe; the mode to run in.
    fn per_call_mode(&self) -> std::io::Result<NsMode> {
        let known = self.state.pick();
        if let Some(Pick::Use(mode) | Pick::Isolated(mode)) = known {
            return Ok(mode);
        }
        let probe = |mode| self.exec(mode, NS_PROBE).map(|out| ns_probe_result(&out.stdout));
        let Some(pick) = repick(known, probe)? else { return Ok(NsMode::MountMaster) };
        self.state.set_pick(Some(pick));
        Ok(match pick {
            Pick::Use(mode) | Pick::Isolated(mode) => mode,
            Pick::NoAnswer => NsMode::MountMaster,
        })
    }

    /// Starts the shell in the remembered mode, or, when none is known, finds it with
    /// [`NS_PROBE`] run as the first command of a shell in each mode ([`repick`]) and
    /// keeps the shell of the mode picked.
    fn open(&mut self) -> std::io::Result<()> {
        let known = self.state.pick();
        if let Some(Pick::Use(mode) | Pick::Isolated(mode)) = known {
            self.session = Some(self.start(mode)?);
            return Ok(());
        }
        let mut shells: [Option<Session>; 2] = [None, None];
        let pick = repick(known, |mode| {
            let mut s = self.start(mode)?;
            let p = self.send(&mut s, NS_PROBE).map(|out| ns_probe_result(&out.stdout));
            shells[(mode == NsMode::Nsenter) as usize] = Some(s);
            p
        })?;
        let [mm, ns] = shells;
        // Still refused: the `--mount-master` shell's failure is the command's.
        let Some(pick) = pick else {
            self.session = mm;
            return Ok(());
        };
        self.state.set_pick(Some(pick));
        self.session = match pick {
            Pick::Use(NsMode::Nsenter) | Pick::Isolated(NsMode::Nsenter) => ns,
            _ => mm,
        };
        Ok(())
    }

    fn run_ok(&mut self, script: &str) -> std::io::Result<CmdOut> {
        let out = self.run(script)?;
        if out.success() {
            Ok(out)
        } else {
            Err(su_failure(&format!("su command failed ({})", out.status()), &out.stdout, &out.stderr_text()))
        }
    }
}

/// The pick from probing each mode with `probe` ([`pick_mode`]). When su didn't answer
/// before (`known` is `NoAnswer`) and still doesn't through `--mount-master`, nothing new
/// is learned: `None`, and `nsenter` isn't tried.
fn repick(known: Option<Pick>, mut probe: impl FnMut(NsMode) -> std::io::Result<Probe>) -> std::io::Result<Option<Pick>> {
    let first = probe(NsMode::MountMaster)?;
    if known == Some(Pick::NoAnswer) && first == Probe::NoAnswer {
        return Ok(None);
    }
    let pick = pick_mode(first, || probe(NsMode::Nsenter))?;
    if let Pick::Isolated(mode) = pick {
        log::warn!("{}", log_safe(&format!("su ({mode:?}) runs outside init's mount namespace: other apps' data is hidden")));
    }
    Ok(Some(pick))
}

/// File access as root. Every operation of one job runs in one root shell (one `su`),
/// started at the job's first operation and ended with the job (when this is dropped).
/// The app makes one per job on Android. Where `su` doesn't pass its stdin on to the
/// shell, each operation runs as its own `su`, as before shells.
pub struct RootFs {
    /// App-writable scratch directory used to stage writes; the root shell keeps its
    /// command output in a private folder there.
    pub tmp_dir: PathBuf,
    shell: Mutex<Shell>,
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

impl RootFs {
    /// Root access through `su`, with the process's remembered root state.
    pub fn new(tmp_dir: PathBuf) -> RootFs {
        let dir = tmp_dir.clone();
        let launch: Launcher = Box::new(move |mode, program| {
            std::fs::create_dir_all(&dir)?;
            Spawned::child(std::process::Command::new("su").args(su_args(program.unwrap_or(ROOT_SHELL), mode == NsMode::MountMaster)))
        });
        let shell_tmp = path_str(&tmp_dir);
        RootFs::with(tmp_dir, launch, &ROOT_STATE, SU_TIMEOUT, &shell_tmp)
    }

    /// Root access through shells `launch` starts (tests: a plain `sh`), remembering
    /// what it learns in `state`; command output kept under `shell_tmp`.
    fn with(tmp_dir: PathBuf, launch: Launcher, state: &'static RootState, timeout: Duration, shell_tmp: &str) -> RootFs {
        let first_wait = timeout.min(FIRST_ANSWER_WAIT);
        RootFs { tmp_dir, shell: Mutex::new(Shell { launch, state, session: None, timeout, first_wait, shell_tmp: shell_tmp.to_string() }) }
    }

    fn shell(&self) -> std::sync::MutexGuard<'_, Shell> {
        self.shell.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self, script: &str) -> std::io::Result<CmdOut> {
        self.shell().run(script)
    }

    /// Removes each of `paths` with `script` (one path's removal), one root command per
    /// chunk (see `remove_scripts`). A path that isn't a plain absolute path fails alone.
    fn remove_in_chunks(&self, paths: &[PathBuf], script: fn(&Path) -> String) -> Vec<std::io::Result<()>> {
        let bad = |p: &Path| {
            (shell_path(p).is_err() || !plain_abs_path(p)).then(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("not removing {}: not a plain absolute path", path_str(p)))
            })
        };
        let ask: Vec<PathBuf> = paths.iter().filter(|p| bad(p).is_none()).cloned().collect();
        // A command per chunk (see `remove_scripts`): bounded in size and time.
        let mut answers = Vec::with_capacity(ask.len());
        let mut from = 0;
        for (n, script) in remove_scripts(&ask, script) {
            let chunk = &ask[from..from + n];
            from += n;
            answers.extend(match self.run(&script) {
                Ok(out) => parse_remove_files(chunk, out.success(), &out.stdout, &out.stderr_text()),
                Err(e) => chunk.iter().map(|_| Err(std::io::Error::new(e.kind(), e.to_string()))).collect(),
            });
        }
        let mut asked = answers.into_iter();
        paths.iter().map(|p| bad(p).map_or_else(|| asked.next().unwrap_or_else(|| Err(std::io::Error::other("no answer"))), Err)).collect()
    }

    fn run_ok(&self, script: &str) -> std::io::Result<CmdOut> {
        self.shell().run_ok(script)
    }
}

impl Fs for RootFs {
    /// `NotFound` only when the file truly isn't there (see `read_script`).
    fn read(&self, p: &Path) -> std::io::Result<Vec<u8>> {
        // A spawn error (NotFound when `su` is missing) is mapped to Other by
        // `read_result`: only the script's marker means the file isn't there.
        shell_path(p)?;
        read_result(self.run(&read_script(p)).map(|out| (out.success(), out.stdout.clone(), out.stderr_text())))
    }

    /// Atomic: see `write_script`.
    fn write(&self, p: &Path, data: &[u8]) -> std::io::Result<()> {
        shell_path(p)?;
        std::fs::create_dir_all(&self.tmp_dir)?;
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = self.tmp_dir.join(format!("osrs-{}-{n}.tmp", std::process::id()));
        let result = std::fs::write(&tmp, data).and_then(|_| {
            let mut shell = self.shell();
            let flush = shell.state.flush();
            let out = shell.run_ok(&write_script_with(&tmp, p, flush))?;
            if String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim() == DIR_UNSYNCED) {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                log::warn!("{}", log_safe(&format!("{name} written, but its folder could not be flushed")));
            }
            if flush.is_none() {
                let found = parse_flush(&out.stdout);
                // For checking on a device which flush its root writes use.
                let how = match found {
                    Flush::File(i) => flush_cmd(i, "FILE").unwrap_or_default(),
                    Flush::Global => "sync (no per-file flush found)".into(),
                };
                // Once per process (and after each "Check again").
                log::info!("{}", log_safe(&format!("root writes flush with {how}")));
                shell.state.set_flush(Some(found));
            }
            Ok(())
        });
        let _ = std::fs::remove_file(&tmp);
        result
    }

    fn info(&self, p: &Path) -> std::io::Result<Option<FileInfo>> {
        shell_path(p)?;
        let out = self.run(&info_script(p))?;
        interpret_info(out.success(), &out.stdout, &out.stderr_text())
    }

    /// One root command for all of them (see `stat_many_script`). A path `info` would
    /// refuse, or one holding a control character (`stat` prints names raw, one per line,
    /// so a newline could make it read as another path's answer), fails alone.
    fn stat_many(&self, paths: &[PathBuf]) -> Vec<std::io::Result<Option<FileInfo>>> {
        let bad = |p: &Path| match shell_path(p) {
            Err(e) => Some(e),
            Ok(s) if s.chars().any(char::is_control) => {
                Some(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("a control character in {}", p.display())))
            }
            Ok(_) => None,
        };
        let ask: Vec<PathBuf> = paths.iter().filter(|p| bad(p).is_none()).cloned().collect();
        let mut asked = if ask.is_empty() {
            Vec::new()
        } else {
            match self.run(&stat_many_script(&ask)) {
                Ok(out) => parse_stat_many(&ask, out.success(), &out.stdout, &out.stderr_text()),
                Err(e) => ask.iter().map(|_| Err(std::io::Error::new(e.kind(), e.to_string()))).collect(),
            }
        }
        .into_iter();
        paths.iter().map(|p| bad(p).map_or_else(|| asked.next().unwrap_or_else(|| Err(std::io::Error::other("no answer"))), Err)).collect()
    }

    fn is_dir(&self, p: &Path) -> std::io::Result<bool> {
        shell_path(p)?;
        let out = self.run(&is_dir_script(p))?;
        interpret_is_dir(out.success(), &out.stdout, &out.stderr_text())
    }

    fn create_dir_all(&self, p: &Path) -> std::io::Result<()> {
        shell_path(p)?;
        self.run_ok(&mkdir_script(p)).map(|_| ())
    }

    fn fix_app_perms(&self, p: &Path) -> std::io::Result<Option<String>> {
        if !in_app_data(shell_path(p)?) {
            return Ok(None);
        }
        let out = self.run_ok(&perms_script(p))?;
        if String::from_utf8_lossy(&out.stdout).contains(CHOWN_FAILED) {
            Ok(Some(format!("chown failed on {}", path_str(p))))
        } else {
            Ok(None)
        }
    }

    fn list_dir(&self, p: &Path) -> std::io::Result<Vec<String>> {
        shell_path(p)?;
        let out = self.run_ok(&list_dir_script(p))?;
        Ok(parse_ls(&String::from_utf8_lossy(&out.stdout)))
    }

    /// One root command for the whole folder (see `list_entries_script`).
    fn list_entries(&self, dir: &Path) -> std::io::Result<Vec<Entry>> {
        shell_path(dir)?;
        let out = self.run(&list_entries_script(dir))?;
        interpret_list_entries(out.success(), &out.stdout, &out.stderr_text())
    }

    fn remove_dir_all(&self, p: &Path) -> std::io::Result<()> {
        if shell_path(p).is_err() || !plain_abs_path(p) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("not removing {}: not a plain absolute path", path_str(p)),
            ));
        }
        self.run_ok(&remove_dir_script(p)).map(|_| ())
    }

    fn remove_file(&self, p: &Path) -> std::io::Result<()> {
        if shell_path(p).is_err() || !plain_abs_path(p) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("not removing {}: not a plain absolute path", path_str(p)),
            ));
        }
        self.run_ok(&remove_file_script(p)).map(|_| ())
    }

    /// One root command per chunk of them (see `remove_scripts`). A path
    /// `remove_file` would refuse fails alone.
    fn remove_files(&self, paths: &[PathBuf]) -> Vec<std::io::Result<()>> {
        self.remove_in_chunks(paths, remove_file_script)
    }

    /// One root command per chunk of them, as `remove_files` (see
    /// `remove_empty_dir_script`).
    fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<std::io::Result<()>> {
        self.remove_in_chunks(paths, remove_empty_dir_script)
    }

    /// One root command for both levels (see `list_entries_deep_script`).
    fn list_entries_deep(&self, dir: &Path) -> std::io::Result<Vec<(Entry, Vec<Entry>)>> {
        shell_path(dir)?;
        let out = self.run(&list_entries_deep_script(dir))?;
        interpret_list_entries_deep(out.success(), &out.stdout, &out.stderr_text())
    }

    /// One root command (see `rename_dir_script`).
    fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> std::io::Result<()> {
        for p in [from, to] {
            if shell_path(p).is_err() || !plain_abs_path(p) {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("not renaming {}: not a plain absolute path", path_str(p))));
            }
        }
        if let Some(o) = origin.filter(|o| o.is_empty() || !o.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("not renaming {}: not an origin: {o:?}", path_str(from))));
        }
        let flush = self.shell().state.flush();
        let out = self.run(&rename_dir_script(from, to, origin, flush))?;
        interpret_rename(out.success(), &out.stdout, &out.stderr_text())?;
        if String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim() == DIR_UNSYNCED) {
            log::warn!("{}", log_safe(&format!("{} renamed, but its folder could not be flushed", path_str(to))));
        }
        Ok(())
    }

    /// One root command (see `create_dir_script`).
    fn create_dir(&self, p: &Path) -> std::io::Result<()> {
        if shell_path(p).is_err() || !plain_abs_path(p) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("not making {}: not a plain absolute path", path_str(p))));
        }
        let out = self.run(&create_dir_script(p))?;
        interpret_create_dir(out.success(), &out.stdout, &out.stderr_text())
    }

    /// `su` missing (spawn fails: not found), refused or failing (non-zero exit) on a
    /// trivial command all mean no root.
    fn root_ok(&self) -> bool {
        let mut shell = self.shell();
        let state = shell.state;
        match state.root.load(Ordering::Relaxed) {
            ROOT_OK => true,
            ROOT_NONE => false,
            _ => {
                // A shell that ran but couldn't set itself up is root that works: the
                // commands then fail saying what went wrong, never as "no root".
                let ok = shell.run_ok(ROOT_PROBE).map_or_else(|e| is_init_failure(&e), |_| true);
                state.root.store(if ok { ROOT_OK } else { ROOT_NONE }, Ordering::Relaxed);
                ok
            }
        }
    }

    /// [`NAMESPACE_NOTE`] when root works but can't reach the game's data.
    fn root_note(&self) -> Option<String> {
        matches!(self.shell().state.pick(), Some(Pick::Isolated(_))).then(|| NAMESPACE_NOTE.to_string())
    }

    /// Forgets the remembered root state, and ends this job's shell: the next command
    /// starts a new one and probes again.
    fn recheck_root(&self) {
        let mut shell = self.shell();
        shell.state.recheck();
        shell.session = None;
    }

    fn stop_game(&self) -> std::io::Result<()> {
        self.run_ok(&stop_game_script()).map(|_| ())
    }

    fn game_running(&self) -> std::io::Result<bool> {
        let out = self.run(GAME_RUNNING_SCRIPT)?;
        interpret_pidof(out.code, &out.stderr_text())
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
        assert!(s.starts_with(r"d='/a/it'\''s/entry swaps.dat'; t='/a/it'\''s/entry swaps.dat.osrs-tmp'.$$; "), "{s}");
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
        type Builder = (&'static str, fn(&Path) -> String);
        let builders: [Builder; 12] = [
            ("entries", list_entries_script),
            ("claim", create_dir_script),
            ("deep", list_entries_deep_script),
            ("rmdir", remove_empty_dir_script),
            ("read", read_script),
            ("rm file", remove_file_script),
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
        let rename = rename_dir_script(p, Path::new(&format!("{GAME_FILE}2")), Some("save"), None);
        assert!(rename.starts_with(&guard) && rename.contains(&no_symlinks(&format!("{GAME_FILE}2"))), "{rename}");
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
        assert_eq!(
            su_failure("su read failed", b"", "cat: Permission denied\n").to_string(),
            "Root access failed: su read failed: cat: Permission denied",
            "prefixed, with the detail kept"
        );
        // An su that merges stderr into stdout.
        assert!(su_failure("su command failed", b"OSRS_SYMLINK\n", "").to_string().contains("symlink"));
        assert!(interpret_read(false, b"OSRS_SYMLINK\n".to_vec(), "").unwrap_err().to_string().contains("symlink"));
    }

    /// `is_dir` says no only when the script said so: a failed `su` or `stat` is an error.
    #[test]
    fn is_dir_tells_no_from_a_failed_check() {
        assert!(interpret_is_dir(true, b"", "").unwrap());
        assert!(!interpret_is_dir(false, b"", "OSRS_NOT_FOUND\n").unwrap());
        assert!(!interpret_is_dir(false, b"", "OSRS_NOT_A_DIR\n").unwrap());
        assert!(!interpret_is_dir(false, b"OSRS_NOT_A_DIR\n", "").unwrap(), "an su that merges stderr into stdout");
        assert!(interpret_is_dir(false, b"", "stat: Permission denied\n").is_err());
        assert!(interpret_is_dir(false, b"", "").is_err(), "su itself failed");
        assert!(interpret_is_dir(false, b"", "OSRS_SYMLINK\n").unwrap_err().to_string().contains("symlink"));
    }

    /// Each shell names its temporary file with its own pid (`$$`): a shell stuck in a
    /// write that timed out never renames, or removes, a newer shell's temporary file.
    #[test]
    fn write_script_names_its_temp_per_shell() {
        for flush in [None, Some(Flush::Global), Some(Flush::File(0))] {
            let s = write_script_with("/c/s.tmp".as_ref(), "/d/x.dat".as_ref(), flush);
            assert!(s.contains("t='/d/x.dat.osrs-tmp'.$$; "), "{s}");
            assert_eq!(s.matches("osrs-tmp").count(), 1, "no other name: {s}");
        }
    }

    /// A write never changes the target until the new file is whole: it is written to
    /// `<target>.osrs-tmp.<shell pid>` in the same folder (a stale one removed first, a new one made
    /// exclusively), given its folder's owner, mode 600 and SELinux context, synced, and only
    /// then renamed over the target. Any failure removes the temporary file and stops.
    #[test]
    fn rootfs_write_is_atomic() {
        let s = write_script("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref());
        let at = |part: &str| s.find(part).unwrap_or_else(|| panic!("{part:?} not in {s}"));
        let vars = format!("d='{GAME_FILE}'; t='{GAME_FILE}.osrs-tmp'.$$; f() {{ rm -f -- \"$t\"; exit 1; }}; ");
        let steps = [
            vars.as_str(),
            "rm -f -- \"$t\" || f; ",
            // Created private (600) from the start; no chmod on a name in the game's folder.
            "( umask 077; set -C; cat -- '/cache/osrs-1.tmp' > \"$t\" ) || f; ",
            // Whatever was opened must be a plain file now, not a link or device put there.
            "{ [ -L \"$t\" ] || [ ! -f \"$t\" ]; } && f; ",
            // The owner is always the folder's (as `perms_script` did), never copied from
            // an existing target that may have the wrong one.
            "o=$(stat -c %u:%g -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1') || f; ",
            "chown -h -- \"$o\" \"$t\" || { echo OSRS_CHOWN_FAILED >&2; f; }; ",
            // The context is the policy's (restorecon), else the folder's.
            "restorecon -- \"$t\" 2>/dev/null || { c=$(stat -c %C -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1' 2>/dev/null) && chcon -h -- \"$c\" \"$t\" 2>/dev/null; }; ",
            "sync -- \"$t\" 2>/dev/null || sync; ",
            "mv -f -- \"$t\" \"$d\" || f; ",
            // Then the folder, which commits the rename.
            "{ sync -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1' 2>/dev/null || sync; } || echo OSRS_DIR_UNSYNCED",
        ];
        let mut last = 0;
        for step in steps {
            let i = at(step);
            assert!(i >= last, "{step:?} out of order in {s}");
            last = i;
        }
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f; { sync -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1' 2>/dev/null || sync; } || echo OSRS_DIR_UNSYNCED"), "{s}");
        // Nothing but the rename writes to the target, and nothing follows a link by chmod.
        assert!(!s.contains("cp ") && !s.contains("> \"$d\"") && !s.contains("chmod"), "{s}");
        // Nothing about the old target's owner or label is copied onto the new file.
        assert!(!s.contains("stat -c %u:%g -- \"$d\"") && !s.contains("stat -c %C -- \"$d\""), "{s}");
        // The sync folder (shared storage) has no owner or context to keep.
        let s = write_script("/cache/osrs-2.tmp".as_ref(), "/storage/emulated/0/Documents/bankstander/current/u0-1/entryswaps.dat".as_ref());
        assert!(!s.contains("chown") && !s.contains("chmod") && !s.contains("restorecon"), "{s}");
        assert!(s.contains("( umask 077; set -C; cat -- '/cache/osrs-2.tmp' > \"$t\" ) || f; "), "{s}");
        assert!(s.contains("&& f; sync -- "), "{s}");
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f; { sync -- '/storage/emulated/0/Documents/bankstander/current/u0-1' 2>/dev/null || sync; } || echo OSRS_DIR_UNSYNCED"), "{s}");
    }

    /// A write flushes only its own file when a per-file flush is known: that command
    /// (a global `sync` only if it fails) right before the rename. With none known yet, the
    /// write tries each per-file flush on its own temporary file, keeps the first that
    /// works on it and fails on a path that can't exist (so a command that ignores its
    /// file, as toybox's `sync` does, is never taken), says which (`OSRS_FSYNC=`), and
    /// falls back to today's `sync`. Either way the bytes are flushed before the rename.
    #[test]
    fn rootfs_write_flushes_only_its_file() {
        let at = |s: &str, part: &str| s.find(part).unwrap_or_else(|| panic!("{part:?} not in {s}"));
        let s = write_script_with("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref(), Some(Flush::File(0)));
        let flush = "fsync -- \"$t\" >/dev/null 2>&1 || sync; ";
        assert!(at(&s, "chown -h") < at(&s, flush) && at(&s, flush) < at(&s, "mv -f --"), "{s}");
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f; { fsync -- '/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1' >/dev/null 2>&1 || sync; } || echo OSRS_DIR_UNSYNCED"), "{s}");
        assert!(!s.contains("sync -- \"$t\" 2>/dev/null || sync"), "no global sync first: {s}");
        let s = write_script_with("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref(), Some(Flush::File(4)));
        assert!(s.contains("dd if=\"$t\" of=\"$t\" conv=notrunc,fsync bs=65536 >/dev/null 2>&1 || sync; mv -f"), "{s}");
        // The fallback is the old flush, word for word.
        assert_eq!(write_script_with("/c/o.tmp".as_ref(), GAME_FILE.as_ref(), Some(Flush::Global)), write_script("/c/o.tmp".as_ref(), GAME_FILE.as_ref()));
        // Not known yet: probed on the file itself, then the rename.
        let s = write_script_with("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref(), None);
        let probe = at(&s, "for __osrs_i in 0 1 2 3 4; do");
        assert!(at(&s, "chown -h") < probe && probe < at(&s, "mv -f --"), "{s}");
        assert!(s.contains("\"__osrs_m$__osrs_i\" \"$t\" >/dev/null 2>&1 && ! \"__osrs_m$__osrs_i\" \"$t/x\" >/dev/null 2>&1"), "{s}");
        assert!(s.contains("echo OSRS_FSYNC=$__osrs_i"), "{s}");
        assert!(s.contains("|| { sync -- \"$t\" 2>/dev/null || sync; echo OSRS_FSYNC=none; }; mv -f"), "{s}");
        assert_eq!(parse_flush(b"OSRS_FSYNC=2\n"), Flush::File(2));
        assert_eq!(parse_flush(b"OSRS_FSYNC=none\n"), Flush::Global);
        assert_eq!(parse_flush(b""), Flush::Global);
        assert_eq!(parse_flush(b"OSRS_FSYNC=9\n"), Flush::Global, "no such command");
    }

    /// The rename is made durable too (A1): right after the `mv`, in the same command (no
    /// extra round trip), the file's folder is flushed with the write's own flush when it
    /// is an `fsync` (they open a folder as well as a file), else with `sync`. A folder
    /// flush that fails is said on stdout, never a failed write: the file is in place.
    #[test]
    fn rootfs_write_flushes_its_folder_after_the_rename() {
        let dir = "'/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/1'";
        let mv = "mv -f -- \"$t\" \"$d\" || f; ";
        let tail = |flush| {
            let s = write_script_with("/cache/osrs-1.tmp".as_ref(), GAME_FILE.as_ref(), flush);
            let i = s.find(mv).unwrap_or_else(|| panic!("no rename in {s}"));
            s[i + mv.len()..].to_string()
        };
        let global = format!("{{ sync -- {dir} 2>/dev/null || sync; }} || echo OSRS_DIR_UNSYNCED");
        assert_eq!(tail(Some(Flush::Global)), global);
        for i in 0..4 {
            let cmd = flush_cmd(i, dir).unwrap();
            assert_eq!(tail(Some(Flush::File(i))), format!("{{ {cmd} >/dev/null 2>&1 || sync; }} || echo OSRS_DIR_UNSYNCED"));
        }
        // `dd` can't rewrite a folder: what is there, `sync`.
        assert_eq!(tail(Some(Flush::File(4))), global);
        // Probed in this command: the probe's pick if it is an `fsync`, else `sync`.
        assert_eq!(
            tail(None),
            format!(
                "{{ if [ -n \"$__osrs_ok\" ] && [ \"$__osrs_i\" -lt 4 ]; then \"__osrs_m$__osrs_i\" {dir} >/dev/null 2>&1 || sync; \
                 else sync -- {dir} 2>/dev/null || sync; fi; }} || echo OSRS_DIR_UNSYNCED"
            )
        );
        // The sync folder's writes too.
        let s = write_script_with("/c/s.tmp".as_ref(), "/storage/emulated/0/Documents/bankstander/current/u0-1/entryswaps.dat".as_ref(), Some(Flush::File(0)));
        assert!(s.ends_with("mv -f -- \"$t\" \"$d\" || f; { fsync -- '/storage/emulated/0/Documents/bankstander/current/u0-1' >/dev/null 2>&1 || sync; } || echo OSRS_DIR_UNSYNCED"), "{s}");
    }

    /// A folder flush that failed after the rename is not a failed write (the file is in
    /// place; it is logged), and costs no extra command.
    #[test]
    fn rootfs_write_with_an_unsynced_folder_succeeds() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let scripts = Arc::new(Mutex::new(Vec::new()));
        let seen = scripts.clone();
        let (launch, _) = fakes(move |_, s| {
            seen.lock().unwrap().push(s.to_string());
            ok("OSRS_FSYNC=0\nOSRS_DIR_UNSYNCED\n")
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        fs.write(Path::new(GAME_FILE), b"x").unwrap();
        assert_eq!(state.flush(), Some(Flush::File(0)), "the probe's answer is still read");
        assert_eq!(scripts.lock().unwrap().len(), 1, "one command per write");
    }

    /// Many paths are checked in one script: each path's own symlink check (builtins only),
    /// then one `stat` for every path that is there; a path that isn't is told missing only
    /// when `stat` says "No such file or directory" for it.
    #[test]
    fn stat_many_is_one_script() {
        let (a, b) = (PathBuf::from(GAME_FILE), PathBuf::from("/data/user/0/x/b c.dat"));
        let s = stat_many_script(&[a.clone(), b.clone()]);
        assert!(s.contains(&format!("__osrs_c 0 {}", no_symlinks_args(GAME_FILE))), "{s}");
        assert!(s.contains("__osrs_c 1 '/data/user/0/x' '/data/user/0/x/b c.dat'"), "{s}");
        assert_eq!(s.matches("stat -c '%s %Y %n' -- \"$@\"").count(), 1, "{s}");
        let out = format!("1 L\n12 1700000000 {GAME_FILE}\n");
        let got = parse_stat_many(&[a.clone(), b.clone()], true, out.as_bytes(), "");
        assert!(got[1].as_ref().unwrap_err().to_string().contains("symlink"), "{got:?}");
        assert_eq!(got[0].as_ref().unwrap().as_ref().unwrap().size, 12);
        let got = parse_stat_many(&[a.clone(), b.clone()], true, b"0 M\n1 E stat: Permission denied\n", "");
        assert!(got[0].as_ref().unwrap().is_none(), "{got:?}");
        assert!(got[1].as_ref().unwrap_err().to_string().contains("Permission denied"), "{got:?}");
        // Not answered at all: an error, never missing.
        let got = parse_stat_many(std::slice::from_ref(&a), true, b"", "stat: something\n");
        assert!(got[0].is_err(), "{got:?}");
        // The command failed (su refused): every path is an error.
        let got = parse_stat_many(&[a, b], false, b"", "su: denied\n");
        assert!(got.iter().all(|r| r.as_ref().is_err_and(|e| e.to_string().contains("su: denied"))), "{got:?}");
    }

    /// A path `stat_many` can't ask (not absolute, or holding a newline that could pass for
    /// another path's line) fails alone; the rest are still asked, in one command.
    #[test]
    fn stat_many_fails_a_bad_path_alone() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let scripts = Arc::new(Mutex::new(Vec::new()));
        let seen = scripts.clone();
        let (launch, _) = fakes(move |_, s| {
            seen.lock().unwrap().push(s.to_string());
            ok(&format!("12 1700000000 {GAME_FILE}\n"))
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        let got = fs.stat_many(&[PathBuf::from("rel.dat"), PathBuf::from(GAME_FILE), PathBuf::from("/data/x\n0 M")]);
        assert!(got[0].is_err() && got[2].is_err(), "{got:?}");
        assert_eq!(got[1].as_ref().unwrap().as_ref().unwrap().size, 12);
        let scripts = scripts.lock().unwrap();
        let asked: Vec<&String> = scripts.iter().filter(|s| s.contains("stat -c '%s %Y %n'")).collect();
        assert_eq!(asked.len(), 1, "{scripts:?}");
        assert!(!asked[0].contains("rel.dat") && !asked[0].contains("/data/x"), "{}", asked[0]);
    }

    /// 500 long paths of backups: deleted in chunks of at most `REMOVE_CHUNK_PATHS` paths
    /// and `REMOVE_CHUNK_BYTES` of script each (review 3 task 1, I1: per-call `su` takes the
    /// script as one argument, capped at 128 KiB, and each command has its own timeout),
    /// every path in exactly one chunk, in order.
    #[test]
    fn remove_files_scripts_are_bounded() {
        let dir = "/storage/emulated/0/Documents/bankstander/osrs_backups/u0-1234567890123456789";
        let paths: Vec<PathBuf> = (0..500).map(|i| PathBuf::from(format!("{dir}/entryswapsalt_20261101_{:06}Z_{}.dat", i, i + 2))).collect();
        let chunks = remove_files_scripts(&paths);
        assert!(chunks.len() >= 500 / REMOVE_CHUNK_PATHS, "{}", chunks.len());
        let mut next = 0;
        for (n, script) in &chunks {
            assert!(*n >= 1 && *n <= REMOVE_CHUNK_PATHS, "{n}");
            assert!(script.len() <= REMOVE_CHUNK_BYTES, "{}", script.len());
            for (i, p) in paths[next..next + n].iter().enumerate() {
                assert!(script.contains(&format!("{}; }} 2>&1 >/dev/null ); then echo '{i} O'", remove_file_script(p))), "path {} in its chunk", next + i);
            }
            assert!(!script.contains(&format!("echo '{n} O'")), "local numbering, {n} paths");
            next += n;
        }
        assert_eq!(next, paths.len(), "every path once");
        // A path too long for a chunk of its own budget still goes, alone.
        let long = PathBuf::from(format!("/data/{}/x.dat", "d".repeat(REMOVE_CHUNK_BYTES)));
        let chunks = remove_files_scripts(&[paths[0].clone(), long, paths[1].clone()]);
        assert_eq!(chunks.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 1, 1]);
    }

    /// `remove_files` runs one command per chunk and maps each chunk's answers back to its
    /// paths: a failed path, a chunk that failed whole, and the paths of the other chunks
    /// are each told apart.
    #[test]
    fn remove_files_maps_chunk_answers_to_paths() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let dir = "/storage/emulated/0/Documents/bankstander/osrs_backups/u0-1";
        let paths: Vec<PathBuf> = (0..150).map(|i| PathBuf::from(format!("{dir}/entryswaps_20261101_{i:06}Z.dat"))).collect();
        let (bad, refused) = (paths[70].clone(), paths[140].clone());
        // Where each chunk starts: index 70's place in its chunk, and 140's chunk.
        let mut starts = vec![0];
        for (n, _) in remove_files_scripts(&paths) {
            starts.push(starts.last().unwrap() + n);
        }
        let chunks = starts.len() - 1;
        let start_of = |i: usize| *starts.iter().rev().find(|s| **s <= i).unwrap();
        let end_of = |i: usize| *starts.iter().find(|s| **s > i).unwrap();
        let local = 70 - start_of(70);
        let commands = Arc::new(AtomicUsize::new(0));
        let counted = commands.clone();
        let (launch, _) = fakes(move |_, s| {
            if !s.contains("set -f; ") {
                return ok("");
            }
            counted.fetch_add(1, Ordering::Relaxed);
            if s.contains(&path_str(&refused)) {
                return Answer::Out(1, Vec::new(), b"su: denied".to_vec());
            }
            let n = s.matches("then echo '").count();
            let out: String = (0..n).map(|i| if i == local && s.contains(&path_str(&bad)) { format!("{i} E not a plain file\n") } else { format!("{i} O\n") }).collect();
            ok(&out)
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        let got = fs.remove_files(&paths);
        assert!(chunks >= 3, "150 paths: at least 3 chunks of at most 64");
        assert_eq!(commands.load(Ordering::Relaxed), chunks, "one command per chunk");
        let denied = start_of(140)..end_of(140);
        for (i, r) in got.iter().enumerate() {
            if i == 70 {
                assert!(r.as_ref().unwrap_err().to_string().contains("not a plain file"), "{i}: {r:?}");
            } else if denied.contains(&i) {
                assert!(r.as_ref().is_err_and(|e| e.to_string().contains("su: denied")), "{i}: {r:?}");
            } else {
                assert!(r.is_ok(), "{i}: {r:?}");
            }
        }
    }

    /// The first write of a job's shell probes the flush; the next writes use what it found.
    #[test]
    fn the_flush_is_probed_once_per_shell() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let scripts = Arc::new(Mutex::new(Vec::new()));
        let seen = scripts.clone();
        let (launch, counts) = fakes(move |_, s| {
            seen.lock().unwrap().push(s.to_string());
            if s.contains("for __osrs_i in") { ok("OSRS_FSYNC=1\n") } else { ok("") }
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        for _ in 0..3 {
            fs.write(Path::new(GAME_FILE), b"x").unwrap();
        }
        let scripts = scripts.lock().unwrap();
        assert_eq!(scripts.len(), 3, "no extra command");
        assert!(scripts[0].contains("for __osrs_i in"));
        for s in &scripts[1..] {
            assert!(!s.contains("for __osrs_i in") && s.contains(&format!("{} >/dev/null 2>&1 || sync; mv", flush_cmd(1, "\"$t\"").unwrap())) && s.contains("/data/adb/ksu/bin/busybox fsync -- \"$t\""), "{s}");
        }
        assert_eq!(started(&counts), (1, 0));
    }

    /// The flush found by one job's first write is kept for the process: the next job's
    /// shell doesn't probe again (nor log it again), until "Check again".
    #[test]
    fn the_flush_is_probed_once_per_state() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let probes = Arc::new(AtomicUsize::new(0));
        let job = || {
            let seen = probes.clone();
            let (launch, _) = fakes(move |_, s| {
                if s.contains("for __osrs_i in") {
                    seen.fetch_add(1, Ordering::Relaxed);
                    ok("OSRS_FSYNC=1\n")
                } else {
                    ok("")
                }
            });
            root_fs(launch, state, Duration::from_secs(10))
        };
        for _ in 0..2 {
            let fs = job();
            fs.write(Path::new(GAME_FILE), b"x").unwrap();
            fs.write(Path::new(GAME_FILE), b"y").unwrap();
        }
        assert_eq!(probes.load(Ordering::Relaxed), 1, "one probe for two jobs");
        state.recheck();
        state.set_pick(Some(Pick::Use(NsMode::MountMaster)));
        job().write(Path::new(GAME_FILE), b"z").unwrap();
        assert_eq!(probes.load(Ordering::Relaxed), 2, "probed again after Check again");
    }

    /// Runs the scripts in a real POSIX `sh` (`/tmp` must exist; on Windows, Git Bash).
    /// Ignored by default: it needs a shell. `cargo test -p osrs-sync -- --ignored sh_`.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_scripts_behave() {
        for shell in some_shells() {
            scripts_behave(&shell);
        }
    }

    fn scripts_behave(shell: &str) {
        let sh = |script: &str| {
            let out = std::process::Command::new(shell).arg("-c").arg(script).output().expect(shell);
            (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let root = format!("/tmp/osrs-sync-sh-{shell}-{}", std::process::id());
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
        // is_dir: no only for a missing path or a file; a path through a file is an error.
        let isd = |path: &PathBuf| {
            let (ok, out, err) = sh(&is_dir_script(path));
            interpret_is_dir(ok, out.as_bytes(), &err)
        };
        assert!(isd(&p(&dir)).unwrap());
        assert!(!isd(&p(&format!("{dir}/nope"))).unwrap(), "missing");
        assert!(!isd(&p(&format!("{dir}/plain"))).unwrap(), "a file");
        assert!(isd(&under_file).is_err(), "not 'no': {:?}", isd(&under_file));
        assert!(sh(&format!("rm -f -- {}", sh_quote(&format!("{dir}/plain")))).0);
        // A new file, then over an old one with a stale temporary file there.
        assert!(sh(&format!("printf one > {}", sh_quote(&staged))).0);
        let (ok, _, err) = sh(&write_script(&p(&staged), &p(&file)));
        assert!(ok, "{err}");
        // The shell's own stale temporary file is replaced; another shell's is left alone.
        let own_stale = format!("printf stale > {}.$$; ", sh_quote(&format!("{file}.osrs-tmp")));
        let other = format!("{file}.osrs-tmp.1");
        assert!(sh(&format!("printf other > {}", sh_quote(&other))).0);
        assert!(sh(&format!("printf two > {}", sh_quote(&staged))).0);
        let (ok, _, err) = sh(&format!("{own_stale}{}", write_script(&p(&staged), &p(&file))));
        assert!(ok, "{err}");
        let (ok, out, err) = sh(&read_script(&p(&file)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap(), b"two");
        let (_, out, _) = sh(&list_dir_script(&p(&dir)));
        assert_eq!(parse_ls(&out), vec!["f.dat", "f.dat.osrs-tmp.1"], "no temporary file of its own left");
        let (ok, out, err) = sh(&read_script(&p(&other)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap(), b"other");
        assert!(sh(&format!("rm -f -- {}", sh_quote(&other))).0);
        // The staged file can't be read: the write fails and the old file stays.
        let (ok, _, _) = sh(&write_script(&p(&format!("{root}/nope")), &p(&file)));
        assert!(!ok);
        let (ok, out, err) = sh(&read_script(&p(&file)));
        assert_eq!(interpret_read(ok, out.into_bytes(), &err).unwrap(), b"two");
        let (_, out, _) = sh(&list_dir_script(&p(&dir)));
        assert_eq!(parse_ls(&out), vec!["f.dat"]);
        let (ok, out, err) = sh(&info_script(&p(&file)));
        assert_eq!(interpret_info(ok, out.as_bytes(), &err).unwrap().unwrap().size, 3);
        // Removing a file: never a folder, never what a link names; the file goes.
        assert!(!sh(&remove_file_script(&p(&dir))).0, "a folder");
        assert!(sh(&is_dir_script(&p(&dir))).0);
        let link = format!("{dir}/link.dat");
        if sh(&format!("ln -s {} {}", sh_quote(&file), sh_quote(&link))).0 && sh(&format!("[ -L {} ]", sh_quote(&link))).0 {
            assert!(!sh(&remove_file_script(&p(&link))).0, "a link");
            assert!(sh(&format!("rm -f -- {}", sh_quote(&link))).0);
        }
        assert!(sh(&remove_file_script(&p(&file))).0);
        let (ok, out, err) = sh(&info_script(&p(&file)));
        assert!(interpret_info(ok, out.as_bytes(), &err).unwrap().is_none(), "gone");
        assert!(!sh(&remove_file_script(&p(&file))).0, "a missing file is an error");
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

    /// The flush probe in a real `sh`: a per-file flush that also "works" on a path that
    /// can't exist (as toybox's `sync`, which ignores its file) is passed over; the next
    /// one that really opens the file (on Git Bash, `dd conv=fsync`) is taken, the write
    /// goes through, and the next write uses it. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_write_flush_probe() {
        for shell in some_shells() {
            write_flush_probe(&shell);
        }
    }

    fn write_flush_probe(shell: &str) {
        let sh = |script: &str| {
            let out = std::process::Command::new(shell).arg("-c").arg(script).output().expect(shell);
            (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let root = format!("/tmp/osrs-sync-flush-{shell}-{}", std::process::id());
        let (staged, file) = (format!("{root}/staged"), format!("{root}/f.dat"));
        assert!(sh(&format!("mkdir -p {} && printf hello > {}", sh_quote(&root), sh_quote(&staged))).0);
        // A `fsync` that ignores its file, as toybox's `sync` would.
        let fake_fsync = "fsync() { return 0; }; ";
        let (ok, out, err) = sh(&format!("{fake_fsync}{}", write_script_with(Path::new(&staged), Path::new(&file), None)));
        assert!(ok, "{err}");
        let found = parse_flush(&out);
        assert!(matches!(found, Flush::File(i) if i > 0), "{found:?}: {}", String::from_utf8_lossy(&out));
        assert_eq!(sh(&format!("cat {}", sh_quote(&file))).1, b"hello");
        assert!(sh(&format!("printf again > {}", sh_quote(&staged))).0);
        let (ok, out, err) = sh(&write_script_with(Path::new(&staged), Path::new(&file), Some(found)));
        assert!(ok && out.is_empty(), "{err}");
        assert_eq!(sh(&format!("cat {}", sh_quote(&file))).1, b"again");
        assert_eq!(sh(&format!("ls -A {}", sh_quote(&root))).1, b"f.dat\nstaged\n", "no temporary file left");
        assert!(sh(&format!("rm -rf -- {}", sh_quote(&root))).0);
    }

    /// The folder flush after the rename in a real `sh` (A1): `fsync` and `sync` are
    /// replaced by functions that log what they were given and the file's bytes at that
    /// moment, so the log shows the folder flushed once the new file is in place, with the
    /// write's own flush (known or just probed), else `sync`. A folder flush that fails
    /// is said, and the write still succeeds. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_write_flushes_the_folder() {
        for shell in some_shells() {
            write_flushes_the_folder(&shell);
        }
    }

    fn write_flushes_the_folder(shell: &str) {
        let sh = |script: &str| {
            let out = std::process::Command::new(shell).arg("-c").arg(script).output().expect(shell);
            (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let root = format!("/tmp/osrs-sync-dirflush-{shell}-{}", std::process::id());
        let dir = format!("{root}/it's here");
        let (staged, file, log) = (format!("{root}/staged"), format!("{dir}/f.dat"), format!("{root}/log"));
        assert!(sh(&format!("mkdir -p {} && printf old > {}", sh_quote(&dir), sh_quote(&file))).0);
        // Logs `<cmd> dir|file <bytes of f.dat>`; fails on a path that isn't there.
        let fakes = |fsync_rc: u8, sync_rc: u8| {
            format!(
                "__log() {{ __c=$1; shift; [ \"$1\" = -- ] && shift; [ -e \"$1\" ] || return 1; \
                 if [ -d \"$1\" ]; then __k=\"dir $1\"; else __k=file; fi; \
                 printf '%s %s %s\\n' \"$__c\" \"$__k\" \"$(cat {f})\" >> {l}; }}; \
                 fsync() {{ __log fsync \"$@\" || return 1; return {fsync_rc}; }}; \
                 sync() {{ [ $# -eq 0 ] && {{ printf 'sync all %s\\n' \"$(cat {f})\" >> {l}; return {sync_rc}; }}; __log sync \"$@\" || return 1; return {sync_rc}; }}; ",
                f = sh_quote(&file),
                l = sh_quote(&log)
            )
        };
        let write = |n: u32, flush: Option<Flush>, fsync_rc: u8, sync_rc: u8| {
            let bytes = format!("v{n}");
            assert!(sh(&format!("printf {bytes} > {} && rm -f -- {}", sh_quote(&staged), sh_quote(&log))).0);
            let (ok, out, err) = sh(&format!("{}{}", fakes(fsync_rc, sync_rc), write_script_with(Path::new(&staged), Path::new(&file), flush)));
            assert!(ok, "{shell} {flush:?}: {err}");
            assert_eq!(sh(&format!("cat {}", sh_quote(&file))).1, bytes);
            (out, sh(&format!("cat {}", sh_quote(&log))).1)
        };
        let dir_line = |cmd: &str, n: u32| format!("{cmd} dir {dir} v{n}\n");
        // Known per-file flush: the file before the rename, its folder after.
        let (out, log) = write(1, Some(Flush::File(0)), 0, 0);
        assert_eq!(out, "");
        assert_eq!(log, format!("fsync file old\n{}", dir_line("fsync", 1)), "{shell}");
        // Probed: the probe picks the fake `fsync` (it fails on a path that isn't there).
        let (out, log) = write(2, None, 0, 0);
        assert_eq!(out, "OSRS_FSYNC=0\n");
        assert!(log.ends_with(&dir_line("fsync", 2)), "{shell}: {log}");
        // Only `sync`: the file's then the folder's.
        let (out, log) = write(3, Some(Flush::Global), 0, 0);
        assert_eq!(out, "");
        assert_eq!(log, format!("sync file v2\n{}", dir_line("sync", 3)), "{shell}");
        // `dd` for the file; the folder with `sync`.
        let (out, log) = write(4, Some(Flush::File(4)), 0, 0);
        assert_eq!(out, "");
        assert_eq!(log, dir_line("sync", 4), "{shell}");
        // A folder `fsync` that fails falls back to a plain `sync`; when that fails too, it
        // is said and the write still stands.
        let (out, log) = write(5, Some(Flush::File(0)), 1, 0);
        assert_eq!(out, "");
        assert!(log.ends_with(&format!("{}sync all v5\n", dir_line("fsync", 5))), "{shell}: {log}");
        let (out, _) = write(6, Some(Flush::File(0)), 1, 1);
        assert_eq!(out, "OSRS_DIR_UNSYNCED\n", "{shell}");
        assert_eq!(sh(&format!("ls -A {}", sh_quote(&dir))).1, "f.dat\n", "no temporary file left");
        assert!(sh(&format!("rm -rf -- {}", sh_quote(&root))).0);
    }

    /// `stat_many` through a real `sh`: present files (a name with a space and a quote),
    /// a missing one, one under a plain file (an error, not missing) and a link, in one
    /// command. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_stat_many_behaves() {
        for shell in some_shells() {
            stat_many_behaves(&shell);
        }
    }

    fn stat_many_behaves(shell: &str) {
        let (launch, shells) = sh_shells(shell);
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launch, state, Duration::from_secs(20));
        let top = format!("/tmp/osrs-sync-statmany-{shell}-{}", std::process::id());
        let root = format!("{top}/a/b/c");
        let p = |s: &str| PathBuf::from(format!("{root}/{s}"));
        fs.create_dir_all(&p("d")).unwrap();
        fs.write(&p("d/it's here.dat"), b"12345").unwrap();
        fs.write(&p("d/plain"), b"x").unwrap();
        let link_made = std::process::Command::new(shell).arg("-c").arg(format!("ln -s {} {} && [ -L {} ]", sh_quote(&format!("{root}/d/plain")), sh_quote(&format!("{root}/d/link")), sh_quote(&format!("{root}/d/link")))).status().is_ok_and(|s| s.success());
        let paths = [p("d/it's here.dat"), p("d/gone.dat"), p("d/plain/under.dat"), p("d/link"), p("d")];
        let got = fs.stat_many(&paths);
        assert_eq!(got[0].as_ref().unwrap().as_ref().unwrap().size, 5, "{got:?}");
        assert!(got[1].as_ref().unwrap().is_none(), "{got:?}");
        assert!(got[2].is_err(), "not missing: {got:?}");
        if link_made {
            assert!(got[3].as_ref().unwrap_err().to_string().contains("symlink"), "{got:?}");
        }
        assert!(got[4].as_ref().unwrap().is_some(), "a folder: {got:?}");
        for (path, r) in paths.iter().zip(&got) {
            let one = fs.info(path);
            assert_eq!(one.as_ref().ok().map(|i| i.as_ref().map(|i| i.size)), r.as_ref().ok().map(|i| i.as_ref().map(|i| i.size)), "{path:?}");
        }
        assert_eq!(shells.load(Ordering::Relaxed), 1, "{shell}");
        fs.remove_dir_all(&PathBuf::from(&top)).unwrap();
    }

    /// `remove_files` through a real `sh`, in one command: plain files go (a name with a
    /// space and a quote); a folder, a link and a missing file are each refused alone.
    /// Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_remove_files_behaves() {
        for shell in some_shells() {
            remove_files_behaves(&shell);
        }
    }

    fn remove_files_behaves(shell: &str) {
        let (launch, shells) = sh_shells(shell);
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launch, state, Duration::from_secs(20));
        let top = format!("/tmp/osrs-sync-rmmany-{shell}-{}", std::process::id());
        let root = format!("{top}/a/b/c");
        let p = |s: &str| PathBuf::from(format!("{root}/{s}"));
        fs.create_dir_all(&p("d/sub")).unwrap();
        fs.write(&p("d/it's here.dat"), b"1").unwrap();
        fs.write(&p("d/two.dat"), b"2").unwrap();
        let link_made = std::process::Command::new(shell).arg("-c").arg(format!("ln -s {} {} && [ -L {} ]", sh_quote(&format!("{root}/d/two.dat")), sh_quote(&format!("{root}/d/link")), sh_quote(&format!("{root}/d/link")))).status().is_ok_and(|s| s.success());
        let paths = [p("d/it's here.dat"), p("d/sub"), p("d/gone.dat"), p("d/link"), p("d/two.dat"), PathBuf::from("relative.dat")];
        let got = fs.remove_files(&paths);
        assert!(got[0].is_ok() && got[4].is_ok(), "{got:?}");
        assert!(got[1].is_err() && got[2].is_err() && got[5].is_err(), "{got:?}");
        if link_made {
            assert!(got[3].is_err(), "{got:?}");
            assert!(fs.info(&p("d/link")).is_err(), "the link is still there");
        }
        assert!(fs.info(&p("d/it's here.dat")).unwrap().is_none() && fs.info(&p("d/two.dat")).unwrap().is_none());
        assert!(fs.is_dir(&p("d/sub")).unwrap(), "a folder is never removed");
        // 500 at once (several chunks, I1): every one goes, each said.
        fs.create_dir_all(&p("many")).unwrap();
        let made = std::process::Command::new(shell).arg("-c").arg(format!("cd {} && i=0; while [ $i -lt 500 ]; do : > \"entryswaps_20261101_$i.dat\"; i=$((i+1)); done", sh_quote(&format!("{root}/many")))).status();
        assert!(made.is_ok_and(|s| s.success()), "{shell}");
        let many: Vec<PathBuf> = (0..500).map(|i| p(&format!("many/entryswaps_20261101_{i}.dat"))).collect();
        assert!(remove_files_scripts(&many).len() > 1, "several commands");
        let got = fs.remove_files(&many);
        assert!(got.iter().all(|r| r.is_ok()), "{:?}", got.iter().find(|r| r.is_err()));
        assert!(fs.list_dir(&p("many")).unwrap().is_empty(), "all gone");
        assert_eq!(shells.load(Ordering::Relaxed), 1, "{shell}");
        fs.remove_dir_all(&PathBuf::from(&top)).unwrap();
    }

    /// Through a real shell: `rename_dir` moves a folder with its files and never over
    /// anything there (a folder or a file); `remove_empty_dirs` removes empty folders only,
    /// never one with files, a file, a link or a missing name, and many in few commands.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_rename_and_remove_dirs_behave() {
        for shell in some_shells() {
            rename_and_remove_dirs_behave(&shell);
        }
    }

    fn rename_and_remove_dirs_behave(shell: &str) {
        let (launch, shells) = sh_shells(shell);
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launch, state, Duration::from_secs(20));
        let top = format!("/tmp/osrs-sync-dirs-{shell}-{}", std::process::id());
        let p = |s: &str| PathBuf::from(format!("{top}/{s}"));
        fs.create_dir_all(&p(".set it's.osrs-tmp")).unwrap();
        fs.write(&p(".set it's.osrs-tmp/entryswaps.dat"), b"1").unwrap();
        fs.create_dir_all(&p("taken")).unwrap();
        fs.write(&p("file"), b"f").unwrap();
        for to in ["taken", "file"] {
            let e = fs.rename_dir(&p(".set it's.osrs-tmp"), &p(to), Some("save")).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists, "{shell} {to}: {e}");
        }
        assert!(fs.rename_dir(&p("file"), &p("other"), None).is_err(), "{shell}: a file is not a folder");
        assert!(fs.list_dir(&p(".set it's.osrs-tmp")).unwrap().iter().all(|n| !n.starts_with(crate::fs::ORIGIN_PREFIX)), "{shell}: a refused rename marks nothing");
        fs.rename_dir(&p(".set it's.osrs-tmp"), &p("2026-12-18_18-15-47Z"), Some("copy-from-u0-5555555555555555555")).unwrap();
        assert_eq!(fs.read(&p("2026-12-18_18-15-47Z/entryswaps.dat")).unwrap(), b"1");
        assert_eq!(fs.read(&p(&format!("2026-12-18_18-15-47Z/{}", crate::fs::SET_COMPLETE))).unwrap(), b"", "{shell}: marked complete");
        assert_eq!(fs.read(&p("2026-12-18_18-15-47Z/.origin-copy-from-u0-5555555555555555555")).unwrap(), b"", "{shell}: its origin marked");
        assert!(!fs.is_dir(&p(".set it's.osrs-tmp")).unwrap());
        let link_made = std::process::Command::new(shell).arg("-c").arg(format!("ln -s {} {} && [ -L {} ]", sh_quote(&format!("{top}/taken")), sh_quote(&format!("{top}/link")), sh_quote(&format!("{top}/link")))).status().is_ok_and(|s| s.success());
        let paths = [p("taken"), p("2026-12-18_18-15-47Z"), p("file"), p("gone"), p("link")];
        let got = fs.remove_empty_dirs(&paths);
        assert!(got[0].is_ok(), "{shell}: {got:?}");
        assert!(got[1].is_err() && got[2].is_err() && got[3].is_err(), "{shell}: {got:?}");
        if link_made {
            assert!(got[4].is_err(), "{shell}: {got:?}");
        }
        assert!(!fs.is_dir(&p("taken")).unwrap() && fs.is_dir(&p("2026-12-18_18-15-47Z")).unwrap());
        assert_eq!(fs.read(&p("file")).unwrap(), b"f");
        // `create_dir` claims a name once.
        fs.create_dir(&p("claim")).unwrap();
        assert_eq!(fs.create_dir(&p("claim")).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists, "{shell}");
        assert_eq!(fs.create_dir(&p("file")).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists, "{shell}");
        assert_eq!(fs.create_dir(&p("no/such")).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}");
        // A folder of 700 sets, each with two files: both listings, in chunks, whole.
        let made = std::process::Command::new(shell)
            .arg("-c")
            .arg(format!("mkdir -p {d} && cd {d} && i=0; while [ $i -lt 700 ]; do mkdir \"s $i\" && : > \"s $i/a.dat\" && : > \"s $i/.b\"; i=$((i+1)); done", d = sh_quote(&format!("{top}/sets"))))
            .status();
        assert!(made.is_ok_and(|s| s.success()), "{shell}");
        assert_eq!(fs.list_entries(&p("sets")).unwrap().len(), 700, "{shell}");
        let deep = fs.list_entries_deep(&p("sets")).unwrap();
        assert_eq!(deep.len(), 700, "{shell}");
        assert!(deep.iter().all(|(e, kids)| e.kind == EntryKind::Dir && kids.len() == 2), "{shell}");
        let many: Vec<PathBuf> = (0..100).map(|i| p(&format!("many/2026-11-01_10-00-00Z_{i}"))).collect();
        assert!(remove_scripts(&many, remove_empty_dir_script).len() > 1, "several commands");
        for d in &many {
            fs.create_dir_all(d).unwrap();
        }
        let got = fs.remove_empty_dirs(&many);
        assert!(got.iter().all(|r| r.is_ok()), "{shell}: {:?}", got.iter().find(|r| r.is_err()));
        assert!(fs.list_dir(&p("many")).unwrap().is_empty(), "{shell}: all gone");
        assert_eq!(shells.load(Ordering::Relaxed), 1, "{shell}");
        fs.remove_dir_all(&PathBuf::from(&top)).unwrap();
    }

    /// What a `remove_files_scripts` script prints is read per path: an answer missing or out of
    /// range is an error, never "removed".
    #[test]
    fn parse_remove_files_reads_each_answer() {
        let paths: Vec<PathBuf> = ["/a/1", "/a/2", "/a/3"].iter().map(PathBuf::from).collect();
        let got = parse_remove_files(&paths, true, b"0 O\n1 E not a plain file\n7 O\n", "");
        assert!(got[0].is_ok());
        assert!(got[1].as_ref().unwrap_err().to_string().contains("not a plain file"), "{got:?}");
        assert!(got[2].is_err(), "no answer: {got:?}");
        assert!(parse_remove_files(&paths, true, b"0 E OSRS_SYMLINK\n", "")[0].as_ref().unwrap_err().to_string().contains("symlink"));
        assert!(parse_remove_files(&paths, false, b"0 O\n", "denied").iter().all(|r| r.is_err()), "su refused");
    }

    use crate::rootshell::fake::{self, Answer};
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    fn leak_state(pick: Option<Pick>) -> &'static RootState {
        let s: &'static RootState = Box::leak(Box::new(RootState::new()));
        s.set_pick(pick);
        s
    }

    /// A launcher of pretend shells: `answer(mode, script)`; counts the shells started
    /// in each mode.
    fn fakes(answer: impl Fn(NsMode, &str) -> Answer + Send + Sync + 'static) -> (Launcher, Arc<[AtomicUsize; 2]>) {
        let counts = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let c = counts.clone();
        let answer = Arc::new(answer);
        let launch: Launcher = Box::new(move |mode, program| {
            c[(mode == NsMode::Nsenter) as usize].fetch_add(1, Ordering::Relaxed);
            let answer = answer.clone();
            Ok(match program {
                None => fake::shell(b"", move |s| answer(mode, s)),
                Some(p) => fake::oneshot(p, |s| answer(mode, s)),
            })
        });
        (launch, counts)
    }

    fn started(c: &[AtomicUsize; 2]) -> (usize, usize) {
        (c[0].load(Ordering::Relaxed), c[1].load(Ordering::Relaxed))
    }

    fn ok(out: &str) -> Answer {
        Answer::Out(0, out.as_bytes().to_vec(), Vec::new())
    }

    fn root_fs(launch: Launcher, state: &'static RootState, timeout: Duration) -> RootFs {
        RootFs::with(std::env::temp_dir(), launch, state, timeout, "/tmp")
    }

    /// Every operation of a job goes through one shell: one `su`, however many commands.
    /// The next job starts its own, in the remembered mode, without probing again.
    #[test]
    fn one_su_per_job() {
        let state = leak_state(None);
        let (launch, counts) = fakes(|_, s| match s {
            NS_PROBE => ok("OSRS_GLOBAL_NS\n"),
            s if s.ends_with("stat -c '%s %Y' -- '/data/x'") => ok("12 1700000000\n"),
            s if s.contains("ls -1A") => ok("1\n2\n"),
            _ => ok(""),
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert!(fs.root_ok());
        for _ in 0..20 {
            assert_eq!(fs.info(Path::new("/data/x")).unwrap().unwrap().size, 12);
            assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1", "2"]);
        }
        assert_eq!(started(&counts), (1, 0), "one shell, probed in it");
        assert_eq!(state.pick(), Some(Pick::Use(NsMode::MountMaster)));
        drop(fs);
        let (launch, counts) = fakes(|_, s| if s == NS_PROBE { panic!("probed again") } else { ok("") });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert!(fs.is_dir(Path::new("/data/x")).unwrap());
        assert!(fs.is_dir(Path::new("/data/y")).unwrap());
        assert_eq!(started(&counts), (1, 0));
    }

    /// When `--mount-master` doesn't reach init's namespace, the `nsenter` shell probed
    /// second is the one kept and used.
    #[test]
    fn the_picked_modes_shell_is_used() {
        let state = leak_state(None);
        let (launch, counts) = fakes(|mode, s| match (mode, s) {
            (NsMode::MountMaster, NS_PROBE) => ok("OSRS_OTHER_NS\n"),
            (NsMode::Nsenter, NS_PROBE) => ok("OSRS_GLOBAL_NS\n"),
            (NsMode::Nsenter, _) => ok("from nsenter\n"),
            (NsMode::MountMaster, _) => ok("from mount-master\n"),
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["from nsenter"]);
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["from nsenter"]);
        assert_eq!(started(&counts), (1, 1));
        assert_eq!(state.pick(), Some(Pick::Use(NsMode::Nsenter)));
        assert_eq!(fs.root_note(), None);
    }

    /// Each command keeps its own exit code in the shared shell: a missing file is
    /// missing, a refused symlink is refused, a failure is an error, and the next
    /// command still works.
    #[test]
    fn exit_codes_per_command_in_one_shell() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let (launch, counts) = fakes(|_, s| {
            if s.contains("/gone") {
                Answer::Out(3, Vec::new(), b"OSRS_NOT_FOUND\n".to_vec())
            } else if s.contains("/link") {
                Answer::Out(4, Vec::new(), b"OSRS_SYMLINK\n".to_vec())
            } else if s.contains("/denied") {
                Answer::Out(1, Vec::new(), b"stat: Permission denied\n".to_vec())
            } else {
                Answer::Out(0, vec![0, 255, b'\n', 1], Vec::new())
            }
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert_eq!(fs.read(Path::new("/data/f")).unwrap(), vec![0, 255, b'\n', 1]);
        assert_eq!(fs.read(Path::new("/data/gone")).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert!(fs.info(Path::new("/data/gone")).unwrap().is_none());
        assert!(fs.read(Path::new("/data/link")).unwrap_err().to_string().contains("symlink"));
        let e = fs.info(Path::new("/data/denied")).unwrap_err();
        assert!(e.to_string().contains("Permission denied"), "{e}");
        assert!(fs.create_dir_all(Path::new("/data/denied")).unwrap_err().to_string().contains("exit status: 1"));
        assert_eq!(fs.read(Path::new("/data/f")).unwrap(), vec![0, 255, b'\n', 1]);
        assert_eq!(started(&counts), (1, 0));
    }

    /// A command that hangs kills the job's shell and fails with `TimedOut`; later
    /// commands fail at once (no new `su`) until "Check again", and the next one after
    /// that starts a fresh shell.
    #[test]
    fn a_timeout_mid_session_starts_a_fresh_shell_after_check_again() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let (launch, counts) = fakes(|_, s| if s.contains("/slow") { Answer::Hang } else { ok("1\n") });
        let fs = root_fs(launch, state, Duration::from_millis(200));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        let e = fs.list_dir(Path::new("/data/slow")).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(!fs.root_ok(), "a timeout means no root for now");
        let e = fs.list_dir(Path::new("/data")).unwrap_err();
        assert!(e.to_string().contains("Check again"), "{e}");
        assert_eq!(started(&counts), (1, 0), "nothing started while hung");
        fs.recheck_root();
        state.set_pick(Some(Pick::Use(NsMode::MountMaster)));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(started(&counts), (2, 0), "a fresh shell");
        assert!(fs.root_ok());
    }

    /// With su refused (no answer in either mode) the decision is remembered: each new
    /// shell is tried once, in `--mount-master` mode. Once su answers, the namespace is
    /// probed again and the new pick is used.
    #[test]
    fn a_remembered_no_answer_is_probed_again_once_su_answers() {
        let state = leak_state(None);
        let launch: Launcher = Box::new(|_, _| Ok(fake::refusing()));
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert!(!fs.root_ok());
        assert_eq!(state.pick(), Some(Pick::NoAnswer));
        let e = fs.read(Path::new("/data/f")).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "refused is never missing");
        assert!(e.to_string().contains("permission denied"), "{e}");
        // A refused su is no running game.
        assert!(fs.game_running().is_err());
        drop(fs);
        // Root granted since: the next job's shell answers the probe.
        let (launch, counts) = fakes(|mode, s| match (mode, s) {
            (NsMode::MountMaster, NS_PROBE) => ok("OSRS_OTHER_NS\n"),
            (NsMode::Nsenter, NS_PROBE) => ok("OSRS_GLOBAL_NS\n"),
            _ => ok("1\n"),
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(state.pick(), Some(Pick::Use(NsMode::Nsenter)));
        assert_eq!(started(&counts), (1, 1));
        // Still refused: one try per shell, no second probe.
        let state = leak_state(Some(Pick::NoAnswer));
        let tries = Arc::new(AtomicUsize::new(0));
        let t = tries.clone();
        let launch: Launcher = Box::new(move |mode, _| {
            assert_eq!(mode, NsMode::MountMaster);
            t.fetch_add(1, Ordering::Relaxed);
            Ok(fake::refusing())
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert!(fs.list_dir(Path::new("/data")).is_err());
        assert_eq!(tries.load(Ordering::Relaxed), 1);
        assert_eq!(state.pick(), Some(Pick::NoAnswer));
    }

    /// An `su` whose shell never gets its stdin: it never says it is ready, and from
    /// then on each command runs as its own `su -c`. The
    /// operation succeeds and nothing is latched. "Check again" tries a shell again.
    #[test]
    fn a_shell_without_stdin_falls_back_to_one_su_per_command() {
        let state = leak_state(None);
        let deaf = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let shells = Arc::new(AtomicUsize::new(0));
        let single = Arc::new(AtomicUsize::new(0));
        let answer = |s: &str| match s {
            NS_PROBE => ok("OSRS_GLOBAL_NS\n"),
            _ => ok("1\n"),
        };
        let (d, sh, si) = (deaf.clone(), shells.clone(), single.clone());
        let launch: Launcher = Box::new(move |_, program| {
            Ok(match program {
                Some(p) => {
                    si.fetch_add(1, Ordering::Relaxed);
                    fake::oneshot(p, answer)
                }
                None => {
                    sh.fetch_add(1, Ordering::Relaxed);
                    if d.load(Ordering::Relaxed) {
                        fake::deaf()
                    } else {
                        fake::shell(b"", answer)
                    }
                }
            })
        });
        let fs = root_fs(launch, state, Duration::from_millis(300));
        let count = || (shells.load(Ordering::Relaxed), single.load(Ordering::Relaxed));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert!(state.per_call());
        assert_eq!(count(), (2, 2), "two deaf shells (root not known yet: one retry); then the probe and the command each their own su");
        assert_eq!(state.pick(), Some(Pick::Use(NsMode::MountMaster)));
        assert!(fs.root_ok(), "nothing latched");
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(count(), (2, 3), "no shell tried again");
        // Check again: a shell is tried again, and used once it gets its commands.
        deaf.store(false, Ordering::Relaxed);
        fs.recheck_root();
        assert!(!state.per_call());
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(count(), (3, 3));
        assert!(!state.per_call());
    }

    /// A2: the process's first shell waits on the root manager's grant prompt, longer than
    /// the start-up wait: while root is not known to work, a second shell is tried before
    /// one `su` per command, and once granted it answers. With root known to work, a deaf
    /// shell falls back at once.
    #[test]
    fn a_grant_prompt_longer_than_the_start_up_wait_gets_a_second_shell() {
        let shells = Arc::new(AtomicUsize::new(0));
        let single = Arc::new(AtomicUsize::new(0));
        let answer = |s: &str| match s {
            NS_PROBE => ok("OSRS_GLOBAL_NS\n"),
            _ => ok("1\n"),
        };
        // The first shell waits on the prompt (deaf); granted meanwhile, the next answers.
        let launcher = |first_deaf_until: usize| -> Launcher {
            let (sh, si) = (shells.clone(), single.clone());
            Box::new(move |_, program| {
                Ok(match program {
                    Some(p) => {
                        si.fetch_add(1, Ordering::Relaxed);
                        fake::oneshot(p, answer)
                    }
                    None if sh.fetch_add(1, Ordering::Relaxed) < first_deaf_until => fake::deaf(),
                    None => fake::shell(b"", answer),
                })
            })
        };
        let count = || (shells.load(Ordering::Relaxed), single.load(Ordering::Relaxed));
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launcher(1), state, Duration::from_millis(300));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert!(!state.per_call(), "the second shell answered: no fallback");
        assert_eq!(count(), (2, 0));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(count(), (2, 0), "the shell is kept");
        // Root known to work (an earlier command ran): a deaf shell falls back at once.
        drop(fs);
        shells.store(0, Ordering::Relaxed);
        let fs = root_fs(launcher(usize::MAX), state, Duration::from_millis(300));
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert!(state.per_call());
        assert_eq!(count(), (1, 1), "one deaf shell, then one su for the command");
    }

    /// A shell that said it is ready, whose first command takes longer than the start-up
    /// wait, is waited for (the full timeout): no fallback, and the command runs once.
    #[test]
    fn a_slow_first_command_is_waited_for_and_runs_once() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let runs = Arc::new(AtomicUsize::new(0));
        let r = runs.clone();
        let (launch, counts) = fakes(move |_, s| {
            if s.contains("ls -1A") {
                r.fetch_add(1, Ordering::Relaxed);
                Answer::After(Duration::from_millis(800), 0, b"1\n".to_vec(), Vec::new())
            } else {
                ok("")
            }
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        fs.shell().first_wait = Duration::from_millis(300);
        assert_eq!(fs.list_dir(Path::new("/data")).unwrap(), vec!["1"]);
        assert_eq!(runs.load(Ordering::Relaxed), 1, "run once");
        assert!(!state.per_call(), "no fallback");
        assert_eq!(started(&counts), (1, 0));
        assert!(fs.root_ok());
    }

    /// A shell that runs but can't set itself up is not "no root": root checks pass, and
    /// each operation fails with the shell's own words.
    #[test]
    fn a_failed_shell_set_up_is_not_no_root() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let launch: Launcher = Box::new(|_, _| Ok(fake::init_fails()));
        let fs = root_fs(launch, state, Duration::from_secs(10));
        assert!(fs.root_ok());
        let e = fs.read(Path::new("/data/f")).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound);
        assert!(e.to_string().contains("mktemp: Read-only file system"), "{e}");
        let e = fs.list_dir(Path::new("/data")).unwrap_err();
        assert!(e.to_string().contains("could not start"), "{e}");
    }

    /// `su` itself missing: an error that says so, never "missing file".
    #[test]
    fn su_missing_is_said() {
        let launch: Launcher = Box::new(|_, _| Err(std::io::Error::new(std::io::ErrorKind::NotFound, "program not found")));
        let fs = root_fs(launch, leak_state(None), Duration::from_secs(10));
        let e = fs.read(Path::new("/data/f")).unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound);
        assert!(e.to_string().contains("`su` binary not found"), "{e}");
        assert!(!fs.root_ok());
        assert_eq!(SU_TIMEOUT, Duration::from_secs(30));
        assert_eq!(su_args(ROOT_SHELL, true), vec!["--mount-master", "-c", "sh"]);
    }

    /// The shells the `sh_` tests run their scripts under: `OSRS_TEST_SHELLS` (space
    /// separated, e.g. "sh dash mksh busybox-sh"), else `sh` and `dash`; only those that
    /// run `-c true` here are kept.
    fn test_shells() -> Vec<String> {
        let names = std::env::var("OSRS_TEST_SHELLS").unwrap_or_else(|_| "sh dash".to_string());
        names
            .split_whitespace()
            .filter(|s| std::process::Command::new(s).arg("-c").arg("true").output().is_ok_and(|o| o.status.success()))
            .map(str::to_string)
            .collect()
    }

    /// [`test_shells`], at least one (the `sh_` tests are run on purpose), each named once.
    fn some_shells() -> Vec<String> {
        let shells = test_shells();
        assert!(!shells.is_empty(), "no shell found (OSRS_TEST_SHELLS, or sh and dash on the PATH)");
        eprintln!("shells: {}", shells.join(" "));
        shells
    }

    /// A launcher of plain `shell` shells (on Windows, Git Bash's `sh` or `dash`), counted,
    /// with a `pidof` that finds nothing (Git Bash has none).
    fn sh_shells(shell: &str) -> (Launcher, Arc<AtomicUsize>) {
        sh_launcher(shell, false)
    }

    /// As [`sh_shells`]; with `deaf`, a shell started to read commands ignores its stdin
    /// and says nothing (an `su` that doesn't pass stdin on), while `su -c` still works.
    fn sh_launcher(shell: &str, deaf: bool) -> (Launcher, Arc<AtomicUsize>) {
        const PIDOF: &str = "pidof() { return 1; }";
        let n = Arc::new(AtomicUsize::new(0));
        let c = n.clone();
        let shell = shell.to_string();
        let launch: Launcher = Box::new(move |_, program| {
            c.fetch_add(1, Ordering::Relaxed);
            let mut cmd = std::process::Command::new(&shell);
            match program {
                Some(p) => {
                    cmd.arg("-c").arg(format!("{PIDOF}\n{p}"));
                }
                None if deaf => {
                    cmd.arg("-c").arg("exec 0</dev/null; sleep 60");
                }
                None => {}
            }
            let mut sp = Spawned::child(&mut cmd)?;
            if program.is_none() && !deaf {
                sp.stdin.write_all(format!("{PIDOF}\n").as_bytes())?;
            }
            Ok(sp)
        });
        (launch, n)
    }

    /// Drives `RootFs` through one real `sh` session: binary files (every byte value, and
    /// lines that look like frame headers) round-trip, each command's exit code is its
    /// own, an `exit` in a script ends only that command, and a hang kills the session.
    /// Ignored by default: it needs a shell. `cargo test -p osrs-sync -- --ignored sh_`.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_session_behaves() {
        for shell in some_shells() {
            session_behaves(&shell);
        }
    }

    fn session_behaves(name: &str) {
        let (launch, shells) = sh_shells(name);
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launch, state, Duration::from_secs(20));
        let root = format!("/tmp/osrs-sync-session-{name}-{}", std::process::id());
        let p = |s: &str| PathBuf::from(format!("{root}/{s}"));
        assert!(fs.root_ok());
        fs.create_dir_all(&p("a b/it's")).unwrap();
        assert!(fs.is_dir(&p("a b/it's")).unwrap());
        let mut data: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        data.extend_from_slice(b"\nOSRS_FRAME_x 0 0 0\nOSRS_NOT_FOUND\nOSRS_SYMLINK\n");
        fs.write(&p("a b/it's/f.dat"), &data).unwrap();
        assert_eq!(fs.read(&p("a b/it's/f.dat")).unwrap(), data);
        assert_eq!(fs.info(&p("a b/it's/f.dat")).unwrap().unwrap().size, data.len() as u64);
        fs.write(&p("a b/it's/empty.dat"), b"").unwrap();
        assert_eq!(fs.read(&p("a b/it's/empty.dat")).unwrap(), b"");
        let mut names = fs.list_dir(&p("a b/it's")).unwrap();
        names.sort();
        assert_eq!(names, vec!["empty.dat", "f.dat"]);
        // Missing, and an error that is not "missing", in the same shell.
        assert_eq!(fs.read(&p("nope")).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert!(fs.info(&p("nope")).unwrap().is_none());
        assert!(fs.info(&p("a b/it's/f.dat/x")).is_err());
        // Exit codes, and a script's `exit` ends only its command.
        let mut shell = fs.shell();
        assert_eq!(shell.run("exit 4").unwrap().code, Some(4));
        assert_eq!(shell.run("echo out; echo err >&2; exit 7").unwrap(), CmdOut { code: Some(7), stdout: b"out\n".to_vec(), stderr: b"err\n".to_vec() });
        assert_eq!(shell.run("cat").unwrap().code, Some(0), "no stdin to eat the next command");
        assert!(shell.run("if then").unwrap().code.is_some_and(|c| c != 0), "a broken script fails alone");
        assert_eq!(shell.run("x='it'\\''s'; printf %s \"$x\"").unwrap().stdout, b"it's");
        drop(shell);
        assert!(!fs.game_running().unwrap());
        assert_eq!(shells.load(Ordering::Relaxed), 1, "one shell for all of it");
        // A hang kills the shell; after Check again a fresh one works.
        let quick = root_fs(sh_shells(name).0, state, Duration::from_millis(500));
        let e = quick.shell().run("sleep 5").unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        quick.recheck_root();
        state.set_pick(Some(Pick::Use(NsMode::MountMaster)));
        assert!(quick.is_dir(&p("a b")).unwrap());
        // A new shell removes folders older shells left behind (after a kill), but only
        // old ones: a running job's stays.
        let pid = std::process::id();
        let (stale, young) = (format!("/tmp/osrs-sh.stale{name}{pid}"), format!("/tmp/osrs-sh.young{name}{pid}"));
        let mut shell = fs.shell();
        let made = shell.run(&format!("mkdir -p {s} {y} && touch -d '30 minutes ago' {s}", s = sh_quote(&stale), y = sh_quote(&young))).unwrap();
        assert!(made.success(), "{}", made.stderr_text());
        drop(shell);
        let next = root_fs(sh_shells(name).0, state, Duration::from_secs(20));
        assert!(next.is_dir(Path::new(&young)).unwrap());
        assert!(!next.is_dir(Path::new(&stale)).unwrap(), "stale folder removed");
        next.remove_dir_all(Path::new(&young)).unwrap();
        // A shell whose private folder is gone (or replaced) stops rather than write
        // through whatever is there now.
        let mut shell = next.shell();
        assert!(shell.run("(sleep 1; rm -rf -- \"$__osrs_d\") </dev/null >/dev/null 2>&1 &").unwrap().success());
        std::thread::sleep(Duration::from_secs(3));
        let out = shell.run("echo hi").unwrap();
        assert_eq!(out.code, None);
        assert!(out.stderr_text().contains("folder was replaced"), "{}", out.stderr_text());
        drop(shell);
        fs.remove_dir_all(&PathBuf::from(&root)).unwrap();
        assert!(!fs.is_dir(&PathBuf::from(&root)).unwrap());
    }

    /// A real shell that ignores its stdin: the job falls back to one `sh -c` per command,
    /// and files still round-trip. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_deaf_shell_falls_back() {
        for shell in some_shells() {
            deaf_shell_falls_back(&shell);
        }
    }

    fn deaf_shell_falls_back(shell: &str) {
        let (launch, started) = sh_launcher(shell, true);
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let fs = root_fs(launch, state, Duration::from_secs(3));
        let root = PathBuf::from(format!("/tmp/osrs-sync-deaf-{shell}-{}", std::process::id()));
        let file = root.join("f.dat");
        fs.create_dir_all(&root).unwrap();
        assert!(state.per_call());
        let data: Vec<u8> = (0..=255u8).collect();
        fs.write(&file, &data).unwrap();
        assert_eq!(fs.read(&file).unwrap(), data);
        assert_eq!(fs.read(&root.join("nope")).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert!(!fs.game_running().unwrap());
        assert!(fs.root_ok());
        fs.remove_dir_all(&root).unwrap();
        assert_eq!(started.load(Ordering::Relaxed), 2 + 6, "{shell}: two deaf shells (root not known yet: one retry), then one per command");
    }

    /// Counts the `Fs` calls that each started their own `su` before one shell per job:
    /// every call, except `fix_app_perms` outside app data (it returned early) and the
    /// remembered root checks.
    struct PerCallSu<'a> {
        fs: &'a RootFs,
        app_data: Vec<String>,
        calls: AtomicUsize,
    }

    impl PerCallSu<'_> {
        fn count(&self) {
            self.calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl Fs for PerCallSu<'_> {
        fn read(&self, p: &Path) -> std::io::Result<Vec<u8>> {
            self.count();
            self.fs.read(p)
        }
        fn write(&self, p: &Path, d: &[u8]) -> std::io::Result<()> {
            self.count();
            self.fs.write(p, d)
        }
        fn info(&self, p: &Path) -> std::io::Result<Option<FileInfo>> {
            self.count();
            self.fs.info(p)
        }
        fn is_dir(&self, p: &Path) -> std::io::Result<bool> {
            self.count();
            self.fs.is_dir(p)
        }
        fn create_dir_all(&self, p: &Path) -> std::io::Result<()> {
            self.count();
            self.fs.create_dir_all(p)
        }
        fn fix_app_perms(&self, p: &Path) -> std::io::Result<Option<String>> {
            // The test's game folders stand in for app data.
            if self.app_data.iter().any(|d| p.to_string_lossy().starts_with(d.as_str())) {
                self.count();
            }
            self.fs.fix_app_perms(p)
        }
        fn game_running(&self) -> std::io::Result<bool> {
            self.count();
            self.fs.game_running()
        }
        fn stop_game(&self) -> std::io::Result<()> {
            self.count();
            self.fs.stop_game()
        }
        fn list_dir(&self, p: &Path) -> std::io::Result<Vec<String>> {
            self.count();
            self.fs.list_dir(p)
        }
        fn list_entries(&self, p: &Path) -> std::io::Result<Vec<Entry>> {
            self.count();
            self.fs.list_entries(p)
        }
        fn remove_dir_all(&self, p: &Path) -> std::io::Result<()> {
            self.count();
            self.fs.remove_dir_all(p)
        }
        fn list_entries_deep(&self, p: &Path) -> std::io::Result<Vec<(Entry, Vec<Entry>)>> {
            self.count();
            self.fs.list_entries_deep(p)
        }
        fn create_dir(&self, p: &Path) -> std::io::Result<()> {
            self.count();
            self.fs.create_dir(p)
        }
        fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> std::io::Result<()> {
            self.count();
            self.fs.rename_dir(from, to, origin)
        }
        fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<std::io::Result<()>> {
            self.count();
            self.fs.remove_empty_dirs(paths)
        }
        fn root_ok(&self) -> bool {
            self.fs.root_ok()
        }
    }

    /// The `su` processes a status refresh, a save and a pull start, with 4 accounts (2 on
    /// u0, 2 on u10), before (one per call) and now (one per job), through real `sh`
    /// shells. Prints the numbers for the report. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_su_spawn_counts() {
        for shell in some_shells() {
            su_spawn_counts(&shell);
        }
    }

    fn su_spawn_counts(shell: &str) {
        use crate::layout::{AccountId, FileKind, Layout, Place};
        const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
        let root = format!("/tmp/osrs-sync-counts-{shell}-{}", std::process::id());
        let l = Layout {
            sync_dir: PathBuf::from(format!("{root}/sync")),
            u0_users: PathBuf::from(format!("{root}/u0/users")),
            u10_users: PathBuf::from(format!("{root}/u10/users")),
            pc_users: None,
        };
        let accts = [AccountId::new(Place::U0, "111"), AccountId::new(Place::U0, "222"), AccountId::new(Place::U10, "333"), AccountId::new(Place::U10, "444")];
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        state.root.store(ROOT_OK, Ordering::Relaxed);
        // Game files, and older copies of them in current/.
        {
            let fs = root_fs(sh_shells(shell).0, state, Duration::from_secs(20));
            for a in &accts {
                let base = a.base(&l).unwrap();
                fs.create_dir_all(&base).unwrap();
                fs.create_dir_all(&l.current_copies(a)).unwrap();
                for k in FileKind::ALL {
                    let data = if k == FileKind::Preferences2 { PREFS.to_vec() } else { format!("1\ngame {}\n", a.key()).into_bytes() };
                    fs.write(&base.join(k.file_name()), &data).unwrap();
                    let old = if k == FileKind::Preferences2 { PREFS.to_vec() } else { b"old copy".to_vec() };
                    fs.write(&l.current_path(a, k), &old).unwrap();
                }
            }
        }
        let app_data = vec![format!("{root}/u0/"), format!("{root}/u10/")];
        // One job: a fresh RootFs, as the app makes for each.
        let job = |f: &dyn Fn(&dyn Fs)| {
            let (launch, shells) = sh_shells(shell);
            let fs = root_fs(launch, state, Duration::from_secs(20));
            let counted = PerCallSu { fs: &fs, app_data: app_data.clone(), calls: AtomicUsize::new(0) };
            f(&counted);
            (counted.calls.load(Ordering::Relaxed), shells.load(Ordering::Relaxed))
        };
        // The Accounts screen's status read (`read_accounts` with names, as at start-up).
        let status = job(&|fs| {
            assert!(fs.root_ok());
            let removed = crate::removed::read(fs, &l);
            let found: Vec<AccountId> = crate::discover(fs, &l).accounts.into_iter().filter(|a| !removed.contains(a)).collect();
            assert_eq!(found.len(), 4);
            let rows = crate::status_for(fs, &l, &found);
            assert_eq!(rows.len(), 12);
            let copies = crate::accounts_with_copies(fs, &l);
            let backups = crate::accounts_with_backups(fs, &l);
            let mut all = found.clone();
            all.extend(copies.into_iter().chain(backups).filter(|a| !found.contains(a)));
            crate::read_names(fs, &l, &all);
        });
        let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap().and_hms_opt(10, 0, 0).unwrap().and_utc();
        let save_one = job(&|fs| {
            let rep = crate::save_profile(fs, &l, &crate::SaveTarget::Game(accts[0].clone()), &[(FileKind::EntrySwaps, b"1\nedited\n".to_vec())], now, &crate::Versions::default()).unwrap();
            assert!(rep.lines.iter().all(|x| x.ok), "{rep:?}");
        });
        let mut p = osrs_formats::Prefs::parse(PREFS).unwrap();
        p.set(crate::accounts::NAME_KEY, osrs_formats::Value::Str("edited".into()));
        let edited_prefs = p.to_bytes().unwrap();
        let save_all = job(&|fs| {
            let files: Vec<(FileKind, Vec<u8>)> = vec![
                (FileKind::EntrySwaps, b"1\nedited 2\n".to_vec()),
                (FileKind::EntrySwapsAlt, b"1\nedited alt\n".to_vec()),
                (FileKind::Preferences2, edited_prefs.clone()),
            ];
            let rep = crate::save_profile(fs, &l, &crate::SaveTarget::Game(accts[1].clone()), &files, now + chrono::Duration::seconds(1), &crate::Versions::default()).unwrap();
            assert!(rep.lines.iter().all(|x| x.ok), "{rep:?}");
        });
        let pull = job(&|fs| {
            let rep = crate::ops::tests::pull_all(fs, &l, now + chrono::Duration::seconds(2)).unwrap();
            assert!(rep.lines.iter().all(|x| x.ok), "{rep:?}");
        });
        println!("su spawns under {shell} (before: one per call / now: one per job), 4 accounts:");
        for (what, (before, now)) in [("status refresh", status), ("save, 1 file", save_one), ("save, 3 files", save_all), ("pull", pull)] {
            println!("  {what}: {before} / {now}");
            assert_eq!(now, 1, "{what}: one shell");
            assert!(before > 10, "{what}: {before}");
        }
        let fs = root_fs(sh_shells(shell).0, state, Duration::from_secs(20));
        fs.remove_dir_all(&PathBuf::from(&root)).unwrap();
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

    fn entry(name: &str, kind: EntryKind, size: u64) -> Entry {
        Entry { name: name.into(), kind, size }
    }

    /// Names end in `/` and a newline; names can't hold a `/`, so a name with spaces or a
    /// newline (even one that looks like a record or a stat line) stays one name. The
    /// stat lines pair with the names in order, group by group.
    #[test]
    fn parse_entries_records() {
        let out = b"a b.dat/\nsub/\nlink/\nx\nforged.dat/\n/\nregular file|12\ndirectory|4096\nsymbolic link|7\nregular empty file|0\n\
                    .tmp/\n/\nregular file|3\n";
        assert_eq!(
            parse_entries(out).unwrap(),
            vec![
                entry("a b.dat", EntryKind::File, 12),
                entry("sub", EntryKind::Dir, 0),
                entry("link", EntryKind::Other, 0),
                entry("x\nforged.dat", EntryKind::File, 0),
                entry(".tmp", EntryKind::File, 3),
            ]
        );
        assert_eq!(parse_entries(b"").unwrap(), vec![]);
        assert_eq!(parse_entries(b"p/\n/\nfifo|0\n").unwrap(), vec![entry("p", EntryKind::Other, 0)]);
        // A name that isn't UTF-8 can't be one of ours: left out, as `LocalFs` does.
        assert_eq!(parse_entries(b"\xff/\nok/\n/\nregular file|1\nregular file|2\n").unwrap(), vec![entry("ok", EntryKind::File, 2)]);
        for bad in [
            &b"a/\n"[..],
            b"a/\n/\n",
            b"a/\nb/\n/\nregular file|1\n",
            b"a/\n/\nregular file|1",
            b"a/\n/\nregular file 1\n",
            b"a/\n/\nregular file|x\n",
            b"a/\n/\n|1\n",
            b"/\n",
            b"a/\n/\nregular file|1\nleftover",
        ] {
            assert_eq!(parse_entries(bad).unwrap_err().kind(), std::io::ErrorKind::InvalidData, "{:?}", String::from_utf8_lossy(bad));
        }
    }

    /// Missing only on the script's marker; a refused symlink, a failed `stat` or `su`
    /// is an error, never "missing" or an entry left out.
    #[test]
    fn list_entries_tells_missing_from_a_failed_check() {
        assert_eq!(interpret_list_entries(true, b"a/\n/\nregular file|1\n", "").unwrap(), vec![entry("a", EntryKind::File, 1)]);
        assert_eq!(interpret_list_entries(false, b"", "OSRS_NOT_FOUND\n").unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert_eq!(interpret_list_entries(false, b"OSRS_NOT_FOUND\n", "").unwrap_err().kind(), std::io::ErrorKind::NotFound);
        let e = interpret_list_entries(false, b"a/\nb/\n/\nregular file|1\n", "stat: 'b': Permission denied\n").unwrap_err();
        assert_ne!(e.kind(), std::io::ErrorKind::NotFound);
        assert!(e.to_string().contains("Permission denied"), "{e}");
        assert_ne!(interpret_list_entries(false, b"", "").unwrap_err().kind(), std::io::ErrorKind::NotFound, "su itself failed");
        assert!(interpret_list_entries(false, b"", "OSRS_SYMLINK\n").unwrap_err().to_string().contains("symlink"));
    }

    /// Both levels: the folder's own groups, then `//` alone, then groups of
    /// `<folder>/<name>` records ending in `//` (which neither part can hold, so a newline
    /// even at the start of a name stays in it). A subfolder's entries go with it; those
    /// of anything that isn't a folder here (a link to one) are left out.
    #[test]
    fn parse_entries_deep_records() {
        let out = b"a.dat/\nset/\nempty/\nlink/\n/\nregular file|1\ndirectory|0\ndirectory|0\nsymbolic link|3\n//\n\
                    set/entryswaps.dat//\nset/x\nodd//\nlink/x.dat//\n//\nregular file|5\nregular file|6\nregular file|7\n\
                    set/.h//\n//\ndirectory|0\n";
        let got = parse_entries_deep(out).unwrap();
        assert_eq!(
            got,
            vec![
                (entry("a.dat", EntryKind::File, 1), vec![]),
                (entry("set", EntryKind::Dir, 0), vec![entry("entryswaps.dat", EntryKind::File, 5), entry("x\nodd", EntryKind::File, 6), entry(".h", EntryKind::Dir, 0)]),
                (entry("empty", EntryKind::Dir, 0), vec![]),
                (entry("link", EntryKind::Other, 0), vec![]),
            ]
        );
        let nl = parse_entries_deep(b"d/\n/\ndirectory|0\n//\nd/\nx//\n//\nregular file|2\n".as_slice()).unwrap();
        assert_eq!(nl[0].1, vec![entry("\nx", EntryKind::File, 2)], "a newline at the start of a name");
        assert_eq!(parse_entries_deep(b"//\n").unwrap(), vec![]);
        for bad in [&b""[..], b"a/\n/\nregular file|1\n", b"//\nd/x//\n//\n", b"//\nnoslash//\n//\nregular file|1\n", b"//\nd/x//\n//\nregular file|1\nleft"] {
            assert_eq!(parse_entries_deep(bad).unwrap_err().kind(), std::io::ErrorKind::InvalidData, "{:?}", String::from_utf8_lossy(bad));
        }
    }

    /// `remove_empty_dirs` runs one command per chunk, as `remove_files` does, each folder
    /// removed with `rmdir` (only an empty one) after its own checks.
    #[test]
    fn remove_empty_dirs_is_one_command_per_chunk() {
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let dir = "/storage/emulated/0/Documents/bankstander/osrs_backups/u0-1";
        let paths: Vec<PathBuf> = (0..100).map(|i| PathBuf::from(format!("{dir}/2026-11-01_10-00-{:02}Z_{}", i % 60, i + 2))).collect();
        let commands = Arc::new(AtomicUsize::new(0));
        let counted = commands.clone();
        let (launch, _) = fakes(move |_, s| {
            if !s.contains("set -f; ") {
                return ok("");
            }
            counted.fetch_add(1, Ordering::Relaxed);
            assert!(s.contains("rmdir -- ") && !s.contains("rm -f") && !s.contains("rm -rf"), "{s}");
            let n = s.matches("then echo '").count();
            ok(&(0..n).map(|i| if i == 1 { format!("{i} E not empty\n") } else { format!("{i} O\n") }).collect::<String>())
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        let got = fs.remove_empty_dirs(&paths);
        let chunks = remove_scripts(&paths, remove_empty_dir_script).len();
        assert!(chunks >= 2, "100 paths: at least two chunks of at most 64");
        assert_eq!(commands.load(Ordering::Relaxed), chunks, "one command per chunk");
        assert!(got[1].as_ref().unwrap_err().to_string().contains("not empty"));
        assert!(got[0].is_ok() && got[99].is_ok());
        assert!(fs.remove_empty_dirs(&[PathBuf::from("relative")])[0].is_err());
    }

    /// The origin marker is made in the rename's own command: in the subshell that makes
    /// the completion mark, just before it, never through a link, before the `mv`. A
    /// backup's rename stays one root command; a token that isn't one is refused unsent.
    #[test]
    fn rename_dir_script_marks_the_origin_in_the_same_command() {
        let (from, to) = (Path::new("/a/b/.x.osrs-tmp"), Path::new("/a/b/x"));
        let s = rename_dir_script(from, to, Some("save"), Some(Flush::Global));
        let mark = s.find("( umask 077; : > '/a/b/.x.osrs-tmp/.origin-save' && : > '/a/b/.x.osrs-tmp/.complete' ) || exit 1; ").unwrap_or_else(|| panic!("{s}"));
        assert!(mark < s.find("mv -- ").unwrap(), "{s}");
        assert!(s.contains("[ -L '/a/b/.x.osrs-tmp/.origin-save' ] && { echo OSRS_SYMLINK >&2; exit 4; }; "), "{s}");
        assert_eq!(s.replace("[ -L '/a/b/.x.osrs-tmp/.origin-save' ] && { echo OSRS_SYMLINK >&2; exit 4; }; ", "").replace(": > '/a/b/.x.osrs-tmp/.origin-save' && ", ""), rename_dir_script(from, to, None, Some(Flush::Global)), "nothing else changes");
        let state = leak_state(Some(Pick::Use(NsMode::MountMaster)));
        let sent = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = sent.clone();
        let (launch, _) = fakes(move |_, s| {
            if s.contains("mv -- ") || s.contains(".origin-") {
                seen.lock().unwrap().push(s.to_string());
            }
            ok("")
        });
        let fs = root_fs(launch, state, Duration::from_secs(10));
        let dir = "/storage/emulated/0/Documents/bankstander/osrs_backups/u0-1";
        fs.rename_dir(Path::new(&format!("{dir}/.2026-12-02_19-54-32Z.osrs-tmp")), Path::new(&format!("{dir}/2026-12-02_19-54-32Z")), Some("back-up-now")).unwrap();
        let got = sent.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "one command: {got:?}");
        assert!(got[0].contains(".origin-back-up-now' && : > ") && got[0].contains("mv -- "), "{got:?}");
        for bad in ["x y", "../x", "", "a'b"] {
            let e = fs.rename_dir(Path::new(&format!("{dir}/.t.osrs-tmp")), Path::new(&format!("{dir}/t")), Some(bad)).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{bad:?}");
        }
        assert_eq!(sent.lock().unwrap().len(), 1, "nothing sent for a bad token");
    }

    /// A rename refuses a folder that is there, saying so (`AlreadyExists`).
    #[test]
    fn rename_dir_tells_a_taken_name() {
        assert!(interpret_rename(true, b"", "").is_ok());
        assert_eq!(interpret_rename(false, b"", "OSRS_EXISTS\n").unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_ne!(interpret_rename(false, b"", "mv: denied\n").unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        let s = rename_dir_script(Path::new("/a/b/.x.osrs-tmp"), Path::new("/a/b/x"), None, Some(Flush::Global));
        assert!(s.contains("mv -- '/a/b/.x.osrs-tmp' '/a/b/x'"), "{s}");
    }

    /// A rename is made durable before it is reported done: its folder is flushed after
    /// the `mv`, in the same command, as a write's folder is (the shell's per-file flush
    /// when it is an `fsync`, else `sync`). A flush that fails after the rename is said,
    /// not an error (the rename is done).
    #[test]
    fn rename_dir_flushes_its_folder() {
        let (from, to) = (Path::new("/a/b/.x.osrs-tmp"), Path::new("/a/b/x"));
        let global = rename_dir_script(from, to, None, Some(Flush::Global));
        let mv = global.find("mv -- ").unwrap();
        assert!(global[mv..].ends_with("mv -- '/a/b/.x.osrs-tmp' '/a/b/x' || exit 1; { sync -- '/a/b' 2>/dev/null || sync; } || echo OSRS_DIR_UNSYNCED"), "{global}");
        let fsync = rename_dir_script(from, to, None, Some(Flush::File(0)));
        assert!(fsync.ends_with("|| exit 1; { fsync -- '/a/b' >/dev/null 2>&1 || sync; } || echo OSRS_DIR_UNSYNCED"), "{fsync}");
        let dd = rename_dir_script(from, to, None, Some(Flush::File(4)));
        assert!(dd.contains("{ sync -- '/a/b' 2>/dev/null || sync; }"), "dd can't flush a folder: {dd}");
        assert_eq!(rename_dir_script(from, to, None, None), global, "not known yet: sync");
        // Marked complete (an empty `.complete`, never through a link), the temporary
        // folder flushed, then renamed: all in the one command.
        let mark = global.find("( umask 077; : > '/a/b/.x.osrs-tmp/.complete' ) || exit 1; { sync -- '/a/b/.x.osrs-tmp' 2>/dev/null || sync; } || exit 1; ").unwrap_or_else(|| panic!("{global}"));
        assert!(mark < mv, "{global}");
        // A link at the mark refuses, saying why (the symlink marker), as every script does.
        assert!(global.contains("[ -L '/a/b/.x.osrs-tmp/.complete' ] && { echo OSRS_SYMLINK >&2; exit 4; }; "), "{global}");
        let refused = interpret_rename(false, b"", "OSRS_SYMLINK\n").unwrap_err();
        assert!(refused.to_string().contains("symlink"), "{refused}");
        assert!(interpret_rename(true, b"OSRS_DIR_UNSYNCED\n", "").is_ok());
    }

    /// `create_dir` claims a folder with a plain `mkdir` (never `-p`: it fails when
    /// anything is there), after the guard; what is there is `AlreadyExists`, a missing
    /// parent `NotFound`.
    #[test]
    fn create_dir_script_claims_the_name() {
        let s = create_dir_script(Path::new("/a/b/.x.osrs-tmp"));
        assert!(s.starts_with(&guard(Path::new("/a/b/.x.osrs-tmp"))), "{s}");
        assert!(s.contains("mkdir -- '/a/b/.x.osrs-tmp' 2>/dev/null || "), "{s}");
        assert!(!s.contains("mkdir -p"), "{s}");
        assert!(interpret_create_dir(true, b"", "").is_ok());
        assert_eq!(interpret_create_dir(false, b"", "OSRS_EXISTS\n").unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(interpret_create_dir(false, b"", "OSRS_NOT_FOUND\n").unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert_eq!(interpret_create_dir(false, b"", "mkdir: denied\n").unwrap_err().kind(), std::io::ErrorKind::Other);
    }

    /// The listings hand names to the external `printf` and `stat` at most
    /// [`LIST_CHUNK`] at a time, so a folder of any size never makes a command line too
    /// long: the names stay in the shell (a function's arguments), split by reference
    /// (`"${1}"` …, never a name in an `eval`).
    #[test]
    fn listings_hand_names_out_in_chunks() {
        for s in [list_entries_script(Path::new("/a/b")), list_entries_deep_script(Path::new("/a/b"))] {
            assert!(s.contains(&format!("while [ $# -gt {LIST_CHUNK} ]; do")), "{s}");
            assert!(s.contains("__osrs_r=\"$__osrs_r \\\"\\${$__osrs_i}\\\"\""), "{s}");
            assert!(s.contains(&format!("shift {LIST_CHUNK}")), "{s}");
            assert_eq!(s.matches("stat -c '%F|%s'").count(), 1, "one listing `stat`, in the chunk function: {s}");
        }
    }

    /// The deep listing in a real `sh`: both levels, hidden folders and names, an empty
    /// folder, a link to a folder never followed; missing is `NotFound`. Ignored by
    /// default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_list_entries_deep_behaves() {
        let shells = some_shells();
        let run = |shell: &str, script: &str| {
            let out = std::process::Command::new(shell).arg("-c").arg(script).output().expect(shell);
            (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let root = format!("/tmp/osrs-sync-deep-{}", std::process::id());
        let dir = format!("{root}/it's");
        let made = run(
            &shells[0],
            &format!(
                "mkdir -p {d}/set {d}/.tmp.osrs-tmp {d}/empty && cd {d} && printf 1 > a.dat && printf 22 > set/entryswaps.dat && printf 3 > set/.h && printf 4 > set/..x && printf 5 > .tmp.osrs-tmp/p.dat",
                d = sh_quote(&dir)
            ),
        );
        assert!(made.0, "{}", made.2);
        // A link is `Other` (Git Bash may copy instead of linking: then none is made).
        let link = format!("{dir}/link");
        let linked = run(&shells[0], &format!("ln -s {} {}", sh_quote(&format!("{dir}/set")), sh_quote(&link))).0 && run(&shells[0], &format!("[ -L {} ]", sh_quote(&link))).0;
        if !linked {
            let _ = run(&shells[0], &format!("rm -rf -- {}", sh_quote(&link)));
        }
        let sorted = |mut v: Vec<(Entry, Vec<Entry>)>| {
            v.sort_by(|a, b| a.0.name.cmp(&b.0.name));
            for (_, kids) in &mut v {
                kids.sort_by(|a, b| a.name.cmp(&b.name));
            }
            v
        };
        let mut want = vec![
            (entry(".tmp.osrs-tmp", EntryKind::Dir, 0), vec![entry("p.dat", EntryKind::File, 1)]),
            (entry("a.dat", EntryKind::File, 1), vec![]),
            (entry("empty", EntryKind::Dir, 0), vec![]),
            (entry("set", EntryKind::Dir, 0), vec![entry("..x", EntryKind::File, 1), entry(".h", EntryKind::File, 1), entry("entryswaps.dat", EntryKind::File, 2)]),
        ];
        if linked {
            want.push((entry("link", EntryKind::Other, 0), vec![]));
        }
        let want = sorted(want);
        for shell in &shells {
            let (ok, out, err) = run(shell, &list_entries_deep_script(Path::new(&dir)));
            assert_eq!(sorted(interpret_list_entries_deep(ok, &out, &err).unwrap()), want, "{shell}: {err}");
            let (ok, out, err) = run(shell, &list_entries_deep_script(Path::new(&format!("{dir}/empty"))));
            assert_eq!(interpret_list_entries_deep(ok, &out, &err).unwrap(), vec![], "{shell}");
            let (ok, out, err) = run(shell, &list_entries_deep_script(Path::new(&format!("{dir}/nope"))));
            assert_eq!(interpret_list_entries_deep(ok, &out, &err).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}");
            // Through a root shell session: rename, then remove the empty folder.
            let (launch, _) = sh_shells(shell);
            let fs = root_fs(launch, leak_state(Some(Pick::Use(NsMode::MountMaster))), Duration::from_secs(20));
            assert_eq!(sorted(fs.list_entries_deep(Path::new(&dir)).unwrap()), want, "{shell}");
            let (from, to) = (PathBuf::from(format!("{dir}/empty")), PathBuf::from(format!("{dir}/moved")));
            fs.rename_dir(&from, &to, Some("save")).unwrap();
            assert!(fs.is_dir(&to).unwrap() && !fs.is_dir(&from).unwrap(), "{shell}");
            assert_eq!(fs.rename_dir(&to, &PathBuf::from(format!("{dir}/set")), Some("save")).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists, "{shell}");
            assert!(fs.is_dir(&PathBuf::from(format!("{dir}/set/../set"))).unwrap(), "{shell}: nothing moved into it");
            assert!(fs.info(&PathBuf::from(format!("{dir}/set/moved"))).unwrap().is_none(), "{shell}");
            // The rename marked it complete and its origin; with the marks gone it is empty.
            assert!(fs.info(&PathBuf::from(format!("{dir}/set/{}", crate::fs::SET_COMPLETE))).unwrap().is_none(), "{shell}: a refused rename marks nothing");
            assert!(fs.info(&PathBuf::from(format!("{dir}/set/.origin-save"))).unwrap().is_none(), "{shell}: nor its origin");
            assert!(fs.remove_files(&[to.join(crate::fs::SET_COMPLETE), to.join(".origin-save")]).iter().all(Result::is_ok), "{shell}");
            let got = fs.remove_empty_dirs(&[to.clone(), PathBuf::from(format!("{dir}/set")), PathBuf::from(format!("{dir}/a.dat"))]);
            assert!(got[0].is_ok() && got[1].is_err() && got[2].is_err(), "{shell}: {got:?}");
            assert!(!fs.is_dir(&to).unwrap() && fs.is_dir(&PathBuf::from(format!("{dir}/set"))).unwrap(), "{shell}");
            fs.create_dir_all(&from).unwrap();
        }
        assert!(run(&shells[0], &remove_dir_script(Path::new(&root))).0);
    }

    /// The listing script's last line: each pattern, then what it matched.
    const LS_CALLS: &str = "__osrs_ls '*' * && __osrs_ls '.[!.]*' .[!.]* && __osrs_ls '..?*' ..?*";

    /// One script lists the folder: the symlink guard first, the folder quoted, hidden
    /// names included, no per-file loop, and one `stat` (which never follows a link) per
    /// group of names.
    #[test]
    fn list_entries_script_shape() {
        let p = Path::new(GAME_FILE).parent().unwrap();
        let s = list_entries_script(p);
        assert!(s.starts_with(&no_symlinks(&path_str(p))), "{s}");
        assert!(s.contains(&format!("cd -- {} || exit 1; ", q(p))), "{s}");
        assert!(s.ends_with(LS_CALLS), "{s}");
        // A lone argument is left out only when it is its pattern, unmatched: a lone entry
        // whose check fails is then an error from `stat`, never an entry left out.
        assert!(s.contains("__osrs_ls() { p=$1; shift; if [ $# -eq 1 ] && [ \"$1\" = \"$p\" ] && [ ! -e \"$1\" ] && [ ! -L \"$1\" ]; then return 0; fi; "), "{s}");
        assert!(s.contains("__osrs_ch '%s/\\n' \"$@\"; }; "), "{s}");
        assert!(s.contains("printf \"$__osrs_f\" \"$@\" '' && LC_ALL=C stat -c '%F|%s' -- \"$@\"; }; "), "{s}");
        let after_guard = &s[no_symlinks(&path_str(p)).len()..];
        assert!(!after_guard.contains("stat -L") && !after_guard.contains("for "), "no per-file loop: {s}");
        assert!(list_entries_script(Path::new("/a/it's")).contains(r"cd -- '/a/it'\''s' || exit 1; "));
    }

    /// The listing script in a real `sh`, alone and through a `RootFs` session: kinds,
    /// sizes, hidden and odd names, a newline in a name, a link never followed, an empty
    /// folder; missing is `NotFound`, a file is an error. Ignored by default: it needs a
    /// shell. `cargo test -p osrs-sync -- --ignored sh_`.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_list_entries_behaves() {
        let run = |shell: &str, script: &str| {
            let out = std::process::Command::new(shell).arg("-c").arg(script).output().expect(shell);
            (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
        };
        let shells = some_shells();
        let sh = |script: &str| run(&shells[0], script);
        let list_in = |shell: &str, dir: &str| {
            let (ok, out, err) = run(shell, &list_entries_script(Path::new(dir)));
            interpret_list_entries(ok, &out, &err).map(|mut v| {
                v.sort_by(|a, b| a.name.cmp(&b.name));
                v
            })
        };
        let root = format!("/tmp/osrs-sync-entries-{}", std::process::id());
        let dir = format!("{root}/it's a dir");
        let made = sh(&format!(
            "mkdir -p {d}/sub {d}/empty && cd {d} && printf 12345 > 'a b.dat' && : > .tmp && printf 1 > ..x && printf 22 > \"it's\" && printf 333 > -n && printf 4444 > '*' && mkdir lone && printf 1 > 'lone/*'",
            d = sh_quote(&dir)
        ));
        assert!(made.0, "{}", made.2);
        let mut want = vec![
            entry("*", EntryKind::File, 4),
            entry("-n", EntryKind::File, 3),
            entry("..x", EntryKind::File, 1),
            entry(".tmp", EntryKind::File, 0),
            entry("a b.dat", EntryKind::File, 5),
            entry("empty", EntryKind::Dir, 0),
            entry("it's", EntryKind::File, 2),
            entry("lone", EntryKind::Dir, 0),
            entry("sub", EntryKind::Dir, 0),
        ];
        // A newline in a name (if the file system takes one) stays in that name.
        let odd = "x\nf 9 forged.dat";
        if sh(&format!("printf 55555 > {}", sh_quote(&format!("{dir}/{odd}")))).0 {
            want.push(entry(odd, EntryKind::File, 5));
        }
        // A link is `Other`, never what it names (Git Bash may copy instead of linking).
        let link = format!("{dir}/link");
        if sh(&format!("ln -s {} {}", sh_quote(&format!("{dir}/sub")), sh_quote(&link))).0 && sh(&format!("[ -L {} ]", sh_quote(&link))).0 {
            want.push(entry("link", EntryKind::Other, 0));
        } else {
            let _ = sh(&format!("rm -rf -- {}", sh_quote(&link)));
        }
        want.sort_by(|a, b| a.name.cmp(&b.name));
        // Every shell found (`dash` is strictly POSIX, as mksh is).
        for shell in &shells {
            let list = |dir: &str| list_in(shell, dir);
            assert_eq!(list(&dir).unwrap(), want, "{shell}");
            assert_eq!(list(&format!("{dir}/empty")).unwrap(), vec![], "{shell}");
            assert_eq!(list(&format!("{dir}/nope")).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}");
            let e = list(&format!("{dir}/a b.dat")).unwrap_err();
            assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{shell}: a file is not a folder: {e}");
            assert_ne!(list(&format!("{dir}/a b.dat/x")).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}: through a file");
            // A lone entry named like its pattern is listed.
            assert_eq!(list(&format!("{dir}/lone")).unwrap(), vec![entry("*", EntryKind::File, 1)], "{shell}");
            // A lone entry whose check fails is an error, never left out. A real one needs
            // EIO or SELinux; one gone between the glob and the check stands in for it.
            let script = list_entries_script(Path::new(&format!("{dir}/empty")));
            let (ok, out, err) = run(shell, &script.replace(LS_CALLS, "__osrs_ls '*' gone"));
            assert!(interpret_list_entries(ok, &out, &err).is_err(), "{shell}: {ok} {err}");
            // The same through one root shell session.
            let (launch, started) = sh_shells(shell);
            let fs = root_fs(launch, leak_state(Some(Pick::Use(NsMode::MountMaster))), Duration::from_secs(20));
            let mut got = fs.list_entries(Path::new(&dir)).unwrap();
            got.sort_by(|a, b| a.name.cmp(&b.name));
            assert_eq!(got, want, "{shell}");
            assert_eq!(fs.list_entries(Path::new(&format!("{dir}/nope"))).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}");
            assert_eq!(started.load(Ordering::Relaxed), 1, "{shell}");
        }
        assert!(sh(&remove_dir_script(Path::new(&root))).0);
    }

    /// Listing a big folder is linear: 5 000 files (more than a year of backups at the
    /// default "keep forever") list well within a few seconds, under every shell found.
    /// The script has no per-file shell loop. Ignored by default: it needs a shell.
    #[test]
    #[ignore = "needs a POSIX sh (on Windows, Git Bash on the PATH) and /tmp"]
    fn sh_list_entries_is_linear() {
        let s = list_entries_script(Path::new("/a/b"));
        assert!(!s.contains("\"$@\" \"$f\"") && !s.contains("for f in"), "{s}");
        let root = format!("/tmp/osrs-sync-entries-big-{}", std::process::id());
        let dir = format!("{root}/d");
        let shells = some_shells();
        let made = std::process::Command::new(&shells[0])
            .arg("-c")
            .arg(format!("mkdir -p {d} && cd {d} && i=0; while [ $i -lt 5000 ]; do : > entryswaps_$i.dat; i=$((i+1)); done", d = sh_quote(&dir)))
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        for shell in &shells {
            let t = std::time::Instant::now();
            let out = std::process::Command::new(shell).arg("-c").arg(list_entries_script(Path::new(&dir))).output().unwrap();
            let took = t.elapsed();
            let got = interpret_list_entries(out.status.success(), &out.stdout, &String::from_utf8_lossy(&out.stderr)).unwrap();
            assert_eq!(got.len(), 5000, "{shell}");
            assert!(got.iter().all(|e| e.kind == EntryKind::File && e.size == 0), "{shell}");
            println!("{shell}: 5000 files listed in {took:?}");
            assert!(took < Duration::from_secs(4), "{shell}: {took:?}");
        }
        let _ = std::process::Command::new(&shells[0]).arg("-c").arg(format!("rm -rf -- {}", sh_quote(&root))).output();
    }

    /// Toybox's `stat -c %F` says "regular file" for an empty file too (GNU says "regular
    /// empty file"): the listing reads it as a file of size 0.
    #[test]
    fn toybox_stat_output_reads_as_files() {
        assert_eq!(parse_entries(b"a/\n/\nregular file|0\n").unwrap(), vec![entry("a", EntryKind::File, 0)]);
        assert_eq!(parse_entries(b"a/\nb/\n/\nregular file|0\nregular empty file|0\n").unwrap(), vec![entry("a", EntryKind::File, 0), entry("b", EntryKind::File, 0)]);
    }

    /// Toybox words a missing file as `stat: '/x': No such file or directory` (GNU:
    /// `stat: cannot statx '/x': …`). The scripts that tell missing from failed
    /// (`stat_many`, `info`, `read`) are run with a `stat` that answers so, under every
    /// shell found (none: nothing to run, said on stderr): missing, never an error. Any
    /// other words (another language too) stay an error.
    #[test]
    fn toybox_missing_text_is_missing() {
        let shells = test_shells();
        if shells.is_empty() {
            eprintln!("toybox_missing_text_is_missing: no shell found; not run");
            return;
        }
        let gone = PathBuf::from(format!("/osrs-sync-none-{}/x", std::process::id()));
        for shell in &shells {
            let run = |stat_says: &str, script: &str| {
                // `$4`: the path (`stat -c %F -- <path>`).
                let fake = format!("stat() {{ echo \"{stat_says}\" >&2; return 1; }}; ");
                let out = std::process::Command::new(shell).arg("-c").arg(format!("{fake}{script}")).output().expect("shell");
                (out.status.success(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
            };
            for said in ["stat: '$4': No such file or directory", "stat: $4: No such file or directory", "stat: cannot statx '$4': No such file or directory"] {
                let (ok, out, err) = run(said, &stat_many_script(std::slice::from_ref(&gone)));
                let got = parse_stat_many(std::slice::from_ref(&gone), ok, &out, &err);
                assert!(matches!(got[0], Ok(None)), "{shell}, {said:?}: {got:?} {}", String::from_utf8_lossy(&out));
                let (ok, out, err) = run(said, &info_script(&gone));
                assert!(matches!(interpret_info(ok, &out, &err), Ok(None)), "{shell}, {said:?}: {err}");
                let (ok, out, err) = run(said, &read_script(&gone));
                assert_eq!(interpret_read(ok, out, &err).unwrap_err().kind(), std::io::ErrorKind::NotFound, "{shell}, {said:?}");
            }
            for said in ["stat: '$4': Permission denied", "stat: '$4': Bestand of map bestaat niet"] {
                let (ok, out, err) = run(said, &stat_many_script(std::slice::from_ref(&gone)));
                assert!(parse_stat_many(std::slice::from_ref(&gone), ok, &out, &err)[0].is_err(), "{shell}, {said:?}");
                let (ok, out, err) = run(said, &info_script(&gone));
                assert!(interpret_info(ok, &out, &err).is_err(), "{shell}, {said:?}");
            }
        }
    }

    /// Writes every script the app sends to the root shell into `target/root-scripts/`,
    /// one `.sh` each, for `sh -n` on the phone (mksh; docs/device-checklist.md). Ignored:
    /// it writes files. `cargo test -p osrs-sync -- --ignored dump_root_scripts`.
    #[test]
    #[ignore = "writes target/root-scripts/*.sh for the device checklist"]
    fn dump_root_scripts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/root-scripts");
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = "/data/user/0/dev.bankstander.app/cache";
        let staged = PathBuf::from(format!("{tmp}/osrs-1-0.tmp"));
        let game = Path::new(GAME_FILE);
        let users = game.parent().unwrap().parent().unwrap();
        let sync = Path::new("/storage/emulated/0/Documents/bankstander/current/u0-1");
        let marker = "OSRS_FRAME_0";
        let mut scripts: Vec<(String, String)> = vec![
            ("init".into(), crate::rootshell::init_line(tmp, marker)),
            ("root-probe".into(), ROOT_PROBE.into()),
            ("ns-probe".into(), NS_PROBE.into()),
            ("write-probe-flush".into(), write_script_with(&staged, game, None)),
            ("write-sync".into(), write_script_with(&staged, game, Some(Flush::Global))),
            ("perms".into(), perms_script(game)),
            ("stat-many".into(), stat_many_script(&[game.to_path_buf(), sync.join("entryswaps.dat")])),
            ("info".into(), info_script(game)),
            ("read".into(), read_script(game)),
            ("is-dir".into(), is_dir_script(users)),
            ("mkdir".into(), mkdir_script(sync)),
            ("list-dir".into(), list_dir_script(users)),
            ("list-entries".into(), list_entries_script(sync)),
            ("remove-file".into(), remove_file_script(&sync.join("entryswaps.dat"))),
            ("remove-files".into(), remove_files_scripts(&[sync.join("entryswaps.dat"), sync.join("it's.dat")]).remove(0).1),
            ("remove-dir".into(), remove_dir_script(sync)),
            ("pidof".into(), GAME_RUNNING_SCRIPT.into()),
            ("force-stop".into(), stop_game_script()),
        ];
        for i in 0..FLUSHES {
            scripts.push((format!("write-flush-{i}"), write_script_with(&staged, game, Some(Flush::File(i)))));
        }
        // As sent in a session: each wrapped in the command line.
        let framed: Vec<(String, String)> = scripts.iter().filter(|(n, _)| n != "init").map(|(n, s)| (format!("framed-{n}"), crate::rootshell::command_line(s, marker))).collect();
        scripts.extend(framed);
        for (name, script) in &scripts {
            let text = if script.ends_with('\n') { script.clone() } else { format!("{script}\n") };
            std::fs::write(dir.join(format!("{name}.sh")), text).unwrap();
        }
        // They parse here, under every shell found.
        for shell in test_shells() {
            for (name, _) in &scripts {
                let out = std::process::Command::new(&shell).arg("-n").arg(dir.join(format!("{name}.sh"))).output().unwrap();
                assert!(out.status.success(), "{shell} -n {name}.sh: {}", String::from_utf8_lossy(&out.stderr));
            }
        }
        eprintln!("wrote {} scripts to {}", scripts.len(), dir.display());
    }
}
