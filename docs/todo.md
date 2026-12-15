# Todo

Active plan: [Review fixes (2026-12-14)](superpowers/plans/2026-12-14-review-fixes.md).
The findings are in `.superpowers/review-2026-12-14/`, which git ignores.

## Review fixes (2026-12-14)

- [x] T1 An unkillable root shell can't hang a job (KernelSU)
- [x] T2 Push and Pull validate swap files and account names up front
- [x] T3 Drafts: one per source, retried, out of Android backups
- [x] T4 Failed checks are errors everywhere; unreadable removed list
- [x] T5 Backup listings cost one root command per folder
- [x] T6 Backup and restore integrity
- [x] T7 Warn before Push or Pull overwrites changes since the last sync
- [x] T8 Sync folder guard, ignore rules and docs
- [x] T9 Desktop: wait for jobs on close, screen reader, log file
- [x] T10 Long backup lists stay fast and readable
- [x] T11 Hardening and reproducible builds
- [x] T12 Split ops.rs (no behaviour change)
- [x] T13 osrs-sync API: private modules, dead code, one wording owner
- [x] T14 Domain logic out of the UI, small structure fixes
- [x] T15 Final review and bookkeeping

Previous plan: [Review fixes (2026-12-09)](superpowers/plans/2026-12-09-review-fixes.md).
The per-task ledgers (reviews, rulings, parked minors) are in `.superpowers/sdd/`, which
git ignores.

## Review fixes (2026-12-09)

- [x] R1 Safe file writes and root file access
- [x] R2 Sync operations correctness
- [x] R3 Editor session safety and app robustness
- [x] R4 One root shell per operation
- [x] R5 Performance and resource use
- [x] R6 Platform and supply chain
- [x] R7 Maintainability, dead code, docs, UX polish
- [x] R8 Drafts of unsaved edits
- [x] R9 Backup retention
- [ ] R10 Clean the git history (controller, after all merges)
- [x] UTC backup names (2026-12-10, fixes P10): new names `…_YYYYMMDD_HHMMSSZ[_N].dat`,
  old local names still read; ordering by UTC instant, display in local time

## Bankstander (2026-12-02), done

[Plan](superpowers/plans/2026-12-02-bankstander.md). Tasks 1 to 13 and the added
tasks 12a to 12ab are complete and reviewed; the tag writes were checked in the game
(Task 13). The specs in `superpowers/specs/` describe the app as built.

## Review

R7: the editor's modules are crate-private (rustc reports dead code), `ui/sync.rs` and
`text_input.rs` are split, report wording has one owner, test seams are test-only, and
the README, `sync-folder.md` and this file match the app. Device checks still pending from
earlier tasks are listed in the ledgers (root shell under Magisk, IME insets).

### Review fixes R1 to R9 (2026-12-10)

All nine tasks are done and reviewed, and a final whole-branch review added one fix
wave. R10 (clean the git history) is left for the controller.

- **R1:** file writes are atomic: a temporary file is synced and renamed over the
  target, and on the phone it keeps the target's owner, mode and SELinux context. A
  failed check is an error, never "missing". Symlinks are refused, `su` has a timeout,
  and a `su` that can't see the game's files is detected.
- **R2:** Pull, Push, Save and Restore are correct on partial failures. Push refuses an
  empty or damaged copy. Swap fields with a comma or line break are refused. A backup is
  skipped when the newest one holds the same bytes. The DST misorder (P10) was skipped
  with evidence.
- **R3:** edits made while a Save, Open, Pull or Push runs are never dropped. Swap text
  is checked as Windows-1252 where it is typed. Panics are logged.
- **R4:** one root shell per operation, with a fallback for a `su` that doesn't relay
  stdin.
- **R5:** the swaps view, bank grid, item search and name suggestions are 10 to 1000
  times faster. The menus are no longer rebuilt unasked ("Update menus").
- **R6:** dependencies are updated and `ttf-parser` is dropped. `tasklist` no longer
  flashes a console. There is a User-Agent and a Licences dialog. A second Android
  activity restarts the app (P7).
- **R7:** crate-private modules, files split, one owner for report wording, docs match.
- **R8:** drafts of unsaved edits are written on close, on Android pause and stop, and
  at most every 30 s. They are offered back at start and removed by Save and Discard.
  A restart waits for a running job without blocking the activity, and doesn't restart
  after Destroy.
- **R9:** Keep backups: "Forever" or "The last N" (N at least 5). Every delete follows a
  strict listing, and a confirm deletes only what it listed. Bringing back a removed
  account asks first, and a restore keeps its source set.
- **Final review fixes:**
  - An old backup that can't be deleted no longer fails a Save, Pull, Push or Restore.
  - Bring back reads the setting strictly.
  - A clock set back stops that file's prune.
  - Leftover backup temporary files are removed when the folder is pruned.

**Still needs a device check (phone), from R1 to R9:**
- mksh and toybox behaviour: `set -C` and umask in mksh, toybox `stat -c %F/%C` output,
  and `chcon -h`.
- A hung root command ends with a timeout on KernelSU Next.
- Under Magisk: the namespace probe, and stdin through `su --mount-master -c sh` or
  nsenter.
- A root `mkdir` in the app cache under SELinux.
- The APK's start-up path.
- The draft written on pause and stop, and the restart wait: with and without a running
  job, and after leaving the app.
- `remove_file` through `su`, for pruning and for a leftover temporary file.
- Keep backups and Bring back on the phone's root listing (a missing folder versus a
  failed check).

### Review fixes T1 to T15 (2026-12-15)

All fourteen tasks are done and reviewed, and a final whole-branch review added one fix
wave.

- **Robustness:** a root shell KernelSU can't kill no longer hangs a job (T1). A
  failed check is an error in status, Pull, Push and Delete (T4). Push and Pull check
  swap files and account names before writing anything (T2).
- **Data integrity:** drafts are kept per source, retried, and stored in
  `no_backup` (T3). Restore makes no duplicate backups. Two operations in one second
  get separate backup rounds. Backup names are parsed strictly (T6).
- **New: changes since the last sync (T7).** `current/<key>/synced.txt` records what
  each Pull, Push and game-folder Save left on both sides. Push warns before replacing
  a game file that changed since then, and Pull asks before replacing a changed copy.
  A file that can't be checked is named in the confirm.
- **Speed:** a backup folder is listed with one root command (5,000 files in 0.55 s
  instead of 21 s). Long backup lists draw only the visible rows (T5, T10).
- **Desktop:** choosing `current/` as the sync folder uses its parent (T8). Closing
  waits for a running job, AccessKit is on, and there is a log file (T9).
- **Build:** the toolchain is pinned to 1.100.1, and `cargo deny check` passes, scoped
  to the targets we ship. Lookups use absolute paths and HTTPS only (T11).
- **Structure:** `ops.rs` is split. osrs-sync's modules are private, and report wording
  has one owner (`Subject::text`). Remove and Bring back moved out of the UI (T12–T14).

**Not verified on this machine:** Visual Studio was uninstalled on 2026-12-14, so tests
ran under the GNU toolchain (`--lib` plus the integration tests). Before merging, run
`cargo apk check -p bankstander --lib` and `cargo test --workspace` with MSVC.
*Update 2026-12-15:* MSVC is gone for good; the build moved to the GNU toolchain (MSYS2
GCC), where `cargo test --workspace`, clippy, `cargo apk check -p bankstander-android`
and the signed APK all pass (`.superpowers/sdd/2026-12-15-windows-gnu/report.md`).

**Still needs a device check (phone, KernelSU Next):**
- The app starts from the APK built from `bankstander-android` (its native library is
  now `libbankstander_android.so`; 2026-12-15), and drafts still flush on pause.
- A hung root command ends the job with a timeout.
- The folder listing script under mksh and toybox: `stat -c %F` type names, a symlink,
  and a lone file that can't be checked.
- Drafts land in `no_backup/drafts`, and old drafts in `drafts/` are still offered.
- The Pull and Push warnings after editing in the game, and after a Save to the game.
