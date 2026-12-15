# Lessons

Patterns learned on this project, to avoid repeating its mistakes.

## Toolchain

- **Use rustup's cargo, MSVC only.** The standalone GNU Rust that used to shadow it on
  PATH was uninstalled (2026-12-10); plain `cargo` is rustup's. The GNU toolchain fails to
  link the workspace (`-lgcc`), so never point this repo at it.
- **`ANDROID_SDK_HOME` points at the old adb folder.** Unset it and set
  `ANDROID_USER_HOME` before sdkmanager or cargo-apk, or they write into `C:\Android`.
- **cargo-apk builds `bankstander-android`.** The APK's settings and the `cdylib` live
  in that crate (2026-12-15); bankstander is only a library and the desktop binary.
  (Before, `cargo apk build -p bankstander` needed `--lib`, or cargo-apk built the
  desktop binary too and panicked after signing.)
- **A rustc internal compiler error during const evaluation** (seen in `crc32fast` and
  `moxcms`) went away on a rerun. Retry once before digging.
- **Desktop tests don't compile the Android code.** Moving code out of a module dropped
  an import only `#[cfg(target_os = "android")]` code used, and every desktop test
  still passed. After touching Android paths, run `cargo apk check -p bankstander-android`
  (the build environment from the README) before committing.
- **Commit before building the APK.** The build label is the commit, with `-dirty`
  for uncommitted changes; an APK from a dirty tree can't be traced back.

## Editing files

- **Python on Windows writes CRLF** unless the file is opened with `newline=''`. Read
  and write with `open(p, encoding='utf-8', newline='')`, and check `grep -c $'\r'`
  before committing. Git normalises the commit, but the working copy then shows as
  changed.
- **Generated text files keep LF:** `cargo about generate … | tr -d '\r'`.

## Git and worktrees

- **Stage only the paths you mean.** A commit the worktree guard refused left its files
  staged, and the next commit swept them in under the wrong message (2162e88). After a
  refused commit, check `git status` before the next one.
- **Commands must name the worktree plainly.** The guard refuses a command that `cd`s to
  a computed path before running git; run git from the worktree root.
- **Never commit Jagex data or private files** (real game files, the alt account's
  `preferences2.dat`). Fixtures under `osrs-formats/tests/fixtures/` are the only game
  files in the repo.

## Testing

- **Desktop tests can't see the phone's sizes.** `min_touch()` is 28 on the desktop and
  `TOUCH` on Android, so a change to `TOUCH` is only checked on a device.
- **No fixed sleeps in tests.** Background work runs on real threads: wait with a
  bounded poll (`test_support::wait_until`), and hold "still running" states with a gate
  the test opens, not a timer.
- **`pub` in a binary's library hides dead code.** Keep modules `pub(crate)` so rustc
  reports what nothing uses; put test-only helpers under `#[cfg(test)]`.
- **Watch the test fail first.** A test written after the fix once passed without it
  (a vacuous assert in `app_bank_tests.rs`); run it against the old code.

## Deleting the user's files (R8, R9)

- **List strictly before deleting.** A listing or check that fails is an error, never
  "nothing there": a preview that read a failed listing as empty skipped its confirm,
  and the next run deleted backups nobody was shown. Tell "missing" only from `info`
  (on the phone, the script's marker), never from a failed `list_dir` or `is_dir`.
- **A confirm deletes only what it showed.** Pass the listed paths along and delete
  their intersection with a fresh strict listing; whatever else would go waits for the
  next prune.
- **Read a setting strictly where a guess could skip a question.** "Unreadable means
  Forever" is safe for pruning, but bringing back a removed account on that guess
  skipped its confirm, and the next run read the real setting and pruned.
- **Clean-up failures must not fail the operation.** A locked old backup made a good
  Save count as failed: the session wasn't read back, its draft stayed, and "Save and
  push" stopped. Count prune failures apart (`Report::prune_failures`) and decide
  success by `op_failures()`.
- **Names carry the device's clock.** A clock set back names a fresh backup older than
  the ones kept; never prune a group whose fresh backup isn't among the newest N.
- **Store instants in UTC, show local.** Local-time backup names misordered the hour
  that comes twice when clocks go back (P10). Names hold UTC with a `Z`; old local names
  are converted once, on parse (repeated hour: the earlier instant); only the display
  converts back to local. Test zone logic with a hand-built zone, never the machine's.

## Android lifecycle (R8)

- **Never block the activity's thread.** A restart that slept while waiting for a job
  starved android-activity's lifecycle handshake (ANR). Wait by polling events
  (`poll_events`), drain input after the poll (not inside its callback, which would
  re-enter the activity's lock), and stop restarting once a poll says Destroy: the user
  left, so the wait goes on by sleeping, bounded, and the app ends.
- **Pause and stop are the last safe moments.** Drafts are written from Java's
  `onActivityPaused`/`onActivityStopped` through a native method registered at start-up
  (guarded against `UnsatisfiedLinkError`, wrapped in `catch_unwind`). Desktop builds
  don't compile this path: check it with `cargo apk check` and on a device.

## The game's files

- **Data is per Jagex account, not per phone profile.** Logging into another account on
  u0 showed none of the swaps or tags: every file lives in `users/<account id>/`.
  Check such assumptions with the user before building on them.
- **Custom withdraw-X lines are separate menus.** `Deposit-14` and `Deposit-X` lines
  are distinct and must never be folded or pruned as duplicates.
- **A fresh account's `preferences2.dat` has no tail sections** (`00 00`); the parser
  once assumed a fixed head and called it truncated.
- **Check process names on the real machine.** The PC client is `osclient.exe`; a
  review claim otherwise was a misread.
- **The user may run an old APK.** When phone feedback shows UI that no longer exists,
  check the installed build label before debugging.

## Build environment (2026-12-15)

- **A pinned toolchain downloads on first use.** rustup treats `channel = "1.100.1"`
  as a separate toolchain from `stable`, even when the versions match. In scripted runs,
  set `RUSTUP_AUTO_INSTALL=0` and name the toolchain (`+…` or `RUSTUP_TOOLCHAIN`) so
  nothing is installed behind the user's back.
- **When MSVC is missing, test with GNU.** `cargo +stable-x86_64-pc-windows-gnu` with
  llvm-mingw as linker runs every `--lib` suite. The editor's cdylib can't link that way
  (PE allows at most 65,535 exports), and nothing replaces `cargo apk check`: say what
  wasn't run. Rust's GNU target asks for `-lgcc`/`-lgcc_eh`, which llvm-mingw lacks: link
  through a wrapper that adds a folder of empty stand-ins plus libunwind
  (`x86_64-w64-mingw32-clang %* -L<stubs> -lunwind`, stubs made with
  `llvm-ar rc libgcc.a` and `libgcc_eh.a`), set as
  `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`, with its own `--target-dir`.

## Root shells (2026-12-15)

- **A `su` child may ignore kill.** KernelSU can leave the root shell alive after
  `Child::kill`. Never wait on it inline: give it a short bounded wait, then hand it to
  a reaper thread, and treat the session as hung.
- **Shell loops that grow `"$@"` are quadratic.** `set -- "$@" "$f"` per file took 21 s
  for 5,000 files. Pass a glob's matches as arguments to a single `printf` and a single
  `stat`, then pair the outputs in Rust.
