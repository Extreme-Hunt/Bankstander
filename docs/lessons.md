# Lessons

Patterns learned on this project, to avoid repeating its mistakes.

## Toolchain

- **Put rustup first on PATH.** This PC also has a standalone GNU Rust in
  `C:\Program Files\Rust stable GNU`, and Git Bash finds its `cargo` first. It fails to
  link the workspace (`-lgcc`). Always run `PATH="$HOME/.cargo/bin:$PATH" cargo …`.
  `rust-toolchain.toml` can't help here: only rustup's cargo reads it.
- **`ANDROID_SDK_HOME` points at the old adb folder.** Unset it and set
  `ANDROID_USER_HOME` before sdkmanager or cargo-apk, or they write into `C:\Android`.
- **`cargo apk build` needs `--lib`.** Without it cargo-apk also builds the desktop
  binary and panics after signing.
- **A rustc internal compiler error during const evaluation** (seen in `crc32fast` and
  `moxcms`) went away on a rerun. Retry once before digging.
- **Desktop tests don't compile the Android code.** Moving code out of a module dropped
  an import only `#[cfg(target_os = "android")]` code used, and every desktop test
  still passed. After touching Android paths, run `cargo apk check -p bankstander --lib`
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
