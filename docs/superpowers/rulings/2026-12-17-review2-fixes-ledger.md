# Round-2 review fixes — ledger

Plan: docs/superpowers/plans/2026-12-17-review2-fixes.md · Findings: docs/reviews/2026-12-16-full-review-2.md

## Progress

Task 1: dispatched (base 8b4f187)
Task 1 concerns for Task 2: version_clash should use looks_damaged_at_rest; for Task 7: pass the same kinds to copy_conflicts
Task 1: complete (commits 8b4f187..77b88b0, review clean, 4 Minor in task-1-review.md for final review)
Task 2: complete (commits 77b88b0..96db94d, review clean, 7 Minor; ⚠️ disk_checked revision check verified by controller at poll.rs:492)
Task 3 notes for Task 8: README:185-188 settings folder, theme spec line 16 lists Quill 8
Task 3: complete (commits 96db94d..2424c5c, review clean, 6 Minor)
Task 4 note for Task 6: device checklist — Copy log pastes; <app>/cache/log.txt appears, logcat still works
Task 4: complete (commits 2424c5c..2ca9a68, review clean after 1 fix round; 2 new Minor in task-4-rereview.md: Copy log has no timeout if Java never answers; read_end no-newline chunk)
Task 5 notes for Task 8: README new scripts/flags, MSYS2 PATH line, fonttools install; theme.rs emoji comment outdated (Task 7/8)
Task 5: complete (commits 2ca9a68..febfc4f, review clean after 1 fix round; Ruling: hook = quick gate, full check.sh --strict before each main ff and APK — 3-4 min per commit too heavy — cost: deny/apk issues found later; Minor 2 left; new Minor build-apk.sh message)
Task 6: complete (commits febfc4f..01b246d, review clean, 5 Minor; stress capped by controller at 30/30 + 6/6 — Ruling: enough evidence after cause shown with injected delay — cost: rarer flake could remain)
Task 7 note for checklist (Task 8/final): quick drag on ≡ handle on Android needs device check
Task 7: complete (commits 01b246d..b4b2ce6, review clean after 1 fix round; open Minor: unsaved_target ignores ticks — for final review)
Task 8: complete (commits b4b2ce6..7e7c1b5, review clean, 4 Minor). Final review next. Controller rulings pending for fix wave: build-apk.sh runs check.sh --strict unless --skip-check.

## Final review

### Final review: review-2 fixes (9c91c44..7e7c1b5, 43 commits, 8 tasks)

Read in passes: the plan and coverage table, the ledger, every task review and re-review,
then the code at HEAD for the save path (osrs-sync ops/versions/rootfs/retention/cache/report,
editor session/controller save, ops, jobs, poll), the settings, logging and build scripts, and
spot checks of the Minors. `cargo test --workspace` was run once at HEAD: all green (bankstander
916 passed, osrs-sync 271 passed, the other crates' suites passed, 0 failed). Nothing was
mutated.

### Strengths

- The version rule really is at the write. `version_guard` (versions.rs:144) runs inside
  `checked_disk` before any backup or write, in both `write_to_game` and `save_files`' folder
  branch. One read is shared by the guard and the "unchanged" check. Restore alone passes
  `MayChange` (restore.rs:94). Push keeps its own per-target version check in `push_data`
  (ops.rs:643), which is equivalent.
- Save safety holds end to end:
  - `write_target` still backs up before writing and refuses to write when the backup fails.
  - The root write is a per-shell temp, fsync'd (probed once per `RootState`), then `mv`.
  - The desktop path is `write_atomic`, which syncs the folder too.
  - `ensure_closed` runs before the first write, before each push target after the first
    (ops.rs:534), and in the save job before `changed_on_disk` (save.rs:57).
  - `CachedFs::game_running` drops its memo (cache.rs:290), so every check is fresh.
- The cross-task seams line up:
  - `Session::version_clash` uses `looks_damaged_at_rest` (session.rs:997).
  - `copy_conflicts` gets the same `d.kinds()` as `push` (ops.rs:108, 172; jobs.rs:414).
  - `record_synced` updates only the kinds written (ops.rs:293), so a ticked subset leaves the
    other record lines alone. Task 7 could not verify this; it is confirmed here.
- Settings: `display.txt` and `versions.txt` are both written with `write_atomic` into
  `dir_for(cache)`. `write_atomic` creates the folder. The migration reads `<cache>/fonts`
  only while the new file is missing, and the Writer coalesces to the latest file.
- Task 8's refactors check out as moves. The H7 split keeps the old nav/top-panel order and
  condition. Task 8's review compared the test lines by multiset, and the run above passes.

### Coverage (spot checks in code)

- Every Important was checked:
  - S2-1: guard at the write (above).
  - H1: `settings::dir_for`, plus migration in `read_moved`.
  - V-1: tracked `scripts/hooks/pre-commit` runs `check.sh --quick`. `--strict` fails on a
    skip. This follows the Task 5 ruling (quick hook, strict before each ff and each APK).
  - V-2: `.cargo/config.toml` plus `RUSTFLAGS` in build-apk.sh, with a LOAD check on every
    packed `.so`.
  - V-3: `test_shells`, the toybox pins, `dump_root_scripts` and `docs/device-checklist.md`.
- Minors checked in code (31):
  - Task 1: W-1 (cache.rs:327 forgets), W-3, W-5 (ops.rs:466/513, restore), W-8
    (`t=….osrs-tmp'.$$`, retention matches `.<digits>`), W-9, W-10 (`InvalidData`, kept and
    reported), E3/V-8 (`flush: Mutex<Option<Flush>>`, logged once), E7 (BTreeMap,
    `last_backup_at`), S2-7 (new `unusable_text`, exhaustive `let Report {…}`), S2-8
    (`retention::apply -> Result`, no editor `NO_ROOT` lines), S2-9 (`read_all` keeps
    other lines), Safe-open-logs.
  - Task 2: W-2, W-4 (session.rs:316), W-6 (`list_backups_strict` at ops.rs:216/228), E8
    (`snapshot`, `keep_history_from`), U1, User-S1.
  - Task 3: H3, E4, H2/S2-6 (per-key parse).
  - Task 4: P1 (every `catch_unwind` site), V-6 (`run_log_line` is verb plus keys through
    `log_safe`), Safe-S1 (CRC, `MAX_BODY`).
  - Task 5: E1 (strip), V-9 (0.1.1).
  - Tasks 6 and 7: U10, U12, H12.
  - Task 8 docs: H5, Safe-open-trust.
- No coverage id is missing. The no-code rulings (H10, H11, E9, U13, User-S2, User-S3,
  Safe-S2, V-11) are recorded in the plan, and the todo items for them exist.

### Issues

#### Critical
None.

#### Important
None.

#### Minor

New (not seen by the per-task reviews):

1. **`log_safe` misses Windows game paths** (crates/osrs-sync/src/report.rs:294).
   - The prefixes are `u0-`, `u10-`, `pc-` and `users/`. On the desktop, `shown()` prints
     PC game paths with backslashes (`…\Old School Runescape\users\123456789012\entryswaps.dat`),
     so a failed line about a PC game file logs the full account id. That is the
     Safe-open-logs gap on the desktop.
   - Fix: accept `users\` as a prefix too, and add a test case.

Carried from progress.md and the task reviews, with a recommendation for each:

| # | Source | Item | Recommend |
|---|---|---|---|
| 2 | T7 re-review | `unsaved_target` (controller/ops.rs:115) ignores the ticks: it asks to Save first or Discard for a target whose dirty files aren't being copied. The source side is already filtered. Filtering is safe: a dirty session is never replaced after the run (`OpenAtStart::after`), and the untouched kinds keep their edits | **Fix** (one `.filter` by `d.kinds()`, plus a test) |
| 3 | T1 M2 | `push_to` stops at a running game and names only the next target. Later targets are left out of Results without a word | **Fix** (name every target not copied, or add "and N more") |
| 4 | T8 M1/M3/M4 | README: `--quick` "tests only" (the root-script tests also run when staged); "asks once" (it asks once per run until Continue); the redundant `cargo apk check` line before the build | **Fix** (wording) |
| 5 | T8 M2 | `ItemsError::Network` covers HTTP status errors, so a 503 shows "offline (…)" | **Fix** (map `ureq::Error::Status` to `Format`, or reword the prefix) |
| 6 | T6 M5 | The checklist's `adb push target/root-scripts /data/local/tmp/osrs-scripts` nests the folder on a second run, and the check then prints `BAD …/*.sh` | **Fix** (push `target/root-scripts/.` or `rm -rf` first) |
| 7 | T3 M2 | Test helpers (app.rs:534, app_versions_tests) pass `old_dir = Path::new("")`, so a stray `display.txt` or `versions.txt` in the crate dir would be migrated into a test | **Fix** (a path that can't exist) |
| 8 | T2 M6 | The `keep_history_from` count rewrite and redo carry are untested | **Fix** (add a redo-after-check assertion) |
| 9 | T6 M3 | `pidof com.jagex.oldscape.android` is written twice (rootfs.rs app vs dump) | **Fix** (one const) |
| 10 | Controller ruling + T5 re-review (a) | `build-apk.sh` doesn't run the gate, and with no `.so` it exits via pipefail without its own message | **Fix** (run `check.sh --strict` unless `--skip-check`, as the controller proposes; let the "No native library" message be reached) |
| 11 | T3 M3 | A newer build's value of a known key (`ui_scale=175`, a new `font=`) is reset and dropped on the next save | **Fix, doc only**: say so in settings.rs's module doc. Keeping the raw line clashes with always-rendered keys |
| 12 | T1 M1, M3 | Nested `Result<Result<…>>` and `Option<Option<…>>`; `too_many_arguments` on `push_to` | Accept (documented, correct) |
| 13 | T2 M1 | `read_only` reparses per call, several times a frame | Accept (small files; cache if profiled) |
| 14 | T2 M2, M3, M7 | No RED for the S2-2 refactor; looser `asked()` oracle; report wording | Accept |
| 15 | T2 M4 | Two wordings for a failed backup listing (Backups… vs retention) | Accept |
| 16 | T2 M5 | menus.rs "options come from the swap file" | Accept (generic, not a file-kind name) |
| 17 | T3 M1 | `Writer::flush` waits forever if the writer thread panics mid-save | Accept (`write_atomic` returns errors; a panic there is not credible) |
| 18 | T3 M4, M5, M6 | No assertion-level RED; report wording; two `use` lines | Accept |
| 19 | T4 M3 | The debug-app panic wording has only a unit test | Accept |
| 20 | T4 re-review | Copy log stays disabled if Java never answers; `read_end` with one huge line | Accept (an unanswered UI-thread post means the app is stuck anyway; harmless) |
| 21 | T5 M2 | A user-typed emoji shows as ◻ in the refusal note | Accept (the game can't store it) |
| 22 | T6 M1 | The `dues` counter is in production code | Accept (a counter under an existing lock, no behaviour) |
| 23 | T6 M2 | `toybox_missing_text_is_missing` asserts nothing without a shell | Accept (every machine of this repo has `sh`) |
| 24 | T6 M4 | Paths from `OSRS_TEST_SHELLS` in /tmp names | Accept (latent, documented as bare names) |
| 25 | T7 M7, nit | Menu-key order; `due.fonts` not cleared on a second offer | Accept |
| 26 | T7 M8 | A tap on ≡ is now a click | Accept; it is on the device checklist (item 14) |

### Declined to judge

- Device behaviour (16 KB load, mksh/toybox scripts, Copy log JNI, the ≡ drag on touch):
  outside a desk review; the checklist covers it.
- Font subset glyph rendering quality and the review PNGs: a human check by ruling (V-11).
- The ≡ handle's 250 ms hold versus "drag at once": an owner decision raised by Task 8, not a
  regression in this range.
- Windows user names inside logged desktop paths (`C:\Users\<name>\…`): the Safe-open-logs
  ruling covers account ids only. It is noted here for the owner, not graded.

### Assessment

**Ready to merge?** With fixes (Minor only).

**Reasoning:** All 83 findings are fixed or ruled as planned. The save path keeps backup-first,
atomic durable writes, a fresh game check and the version rule at the write. The cross-task
seams (versions × gating × ticks, settings × logs × Android size, subsets × font revision) are
consistent, and the full test suite passes at HEAD. What remains is wording, small test gaps,
and one desktop log-redaction gap, all suited to a single fix wave.

## Final fix wave

Items 1–11 fixed, one commit each; items 12–26 untouched (accepted). RED first where the
behaviour changed (1, 2, 3, 5, 7), each test seen failing before the fix; item 8 adds tests
only, checked by mutation instead.

| # | Commit | What |
|---|---|---|
| 1 | a537d65 | `log_safe` also takes `users\` as a prefix; test with a desktop PC game path (RED: the id was logged whole) |
| 2 | 834c1c8 | `unsaved_target` counts only dirty files in `d.kinds()`; test `copy_into_open_account_skips_edits_in_files_not_copied` (RED: Save first was asked) |
| 3 | 762223a | `push_to` writes "not copied: the game is running" for the target that hit the running game and every one after it; `push_checks_the_game_before_each_target` now has three targets (RED: the third had no line) |
| 4 | 60b963f | README: `--quick` also runs the root-script tests when staged (check.sh's comment too); "asks … once per run, each run until you choose Continue"; the Build block's `cargo apk check` line dropped |
| 5 | 8c6f322 | `request_error`: `ureq::Error::Status` is `ItemsError::Format("the wiki answered HTTP 503 Service Unavailable")`, anything else stays Network; test `an_http_error_status_is_not_offline` (RED: it said offline) |
| 6 | 76fb2de | Checklist item 2: `adb shell rm -rf /data/local/tmp/osrs-scripts` before the push |
| 7 | 07de25a | `settings::NO_OLD_DIR` (test-only, `<manifest dir>/Cargo.toml/no-old-settings`, inside a file so it can't exist) replaces `Path::new("")` in `App::saved_display` and app_versions_tests; test `the_tests_old_dir_cannot_exist` (RED with `""`: relative) |
| 8 | 488bd73 | `keep_history_from_carries_redo_with_the_new_counts`: redo after the check, a new edit of the file read again counts 1; fails with the redo carry removed and with the count rewrite removed |
| 9 | 4b33b7a | `GAME_RUNNING_SCRIPT` const, used by `game_running` and `dump_root_scripts` |
| 10 | 34e9d8a | `build-apk.sh` runs `bash scripts/check.sh --strict` first unless `--skip-check`; the `.so` listing's grep can't end the run under pipefail, so "No native library in …" prints before exit 1 (checked with a fake APK holding no `.so`); README (Build, `--strict` note) and the checklist's "Before you start" say so |
| 11 | 6548c81 | settings.rs module doc: a later build's new value of a known key is reset to the default and written over on the next save, and why the raw line isn't kept |

Rulings:

- Item 3: one line per target not copied, not "and N more" — each target is a line in
  Results already, and a key per line keeps `log_safe` and the per-account reading simple
  — cost: a long run with the game started early lists every remaining target.
- Item 5: the status maps to `Format` and its text drops the request URL ("the wiki
  answered HTTP 503 Service Unavailable") — the URL is the long bucket query, useless in
  Settings — cost: the log no longer shows which URL answered (there is only one).
- Item 7: the RED test checks the helper path (absolute, and no settings file under it)
  rather than planting a stray `display.txt` in the crate folder — a planted file would
  race other tests and could be left behind — cost: the test guards the constant, not each
  call site; both call sites now use it and no `Path::new("")` old dir is left.
- Item 8: tests only, so no RED; instead two mutations (redo not carried, counts not
  rewritten) were each seen to fail the new test — cost: none beyond the mutation runs.
- Item 10: build-apk.sh calls `bash scripts/check.sh --strict` (not `./`), so it doesn't
  depend on the exec bit on Windows checkouts — cost: none.

Gate and build: `bash scripts/build-apk.sh` (the strict gate run by the script itself, not
skipped): "All checks passed."; LOAD alignment 0x4000 OK (all four LOAD segments of
`lib/arm64-v8a/libbankstander_android.so` at 0x4000); `target/release/apk/bankstander.apk`
version 0.1.1, 6340979 bytes.

## Final fix wave re-review

### Final fix wave re-review (7e7c1b5..HEAD)
Items 1-11: all ADDRESSED. Read-only, from the diff and the files at HEAD; no cargo run.
1 report.rs:294 `users\` prefix; word_start holds after `\`; `Users\me` (no digits) untouched; test added.
2 controller/ops.rs:116 filters dirty() by d.kinds(); test added.
3 ops.rs push_to: `targets[i..]` one line each; 3-target test.
4 README/check.sh wording matches check.sh (root-script step runs before the quick exit).
5 items lib.rs request_error: Status -> Format; others Network; test.
6 checklist rm -rf before push.
7 settings::NO_OLD_DIR (cfg(test), inside Cargo.toml); both call sites use it.
8 session.rs test added.
9 rootfs.rs GAME_RUNNING_SCRIPT used in both places.
10 build-apk.sh: gate runs before env/build; failing check.sh exits via set -e; --skip-check/-h/unknown (exit 2) parsed; `{ grep || true; }` lets "No native library" be reached.
11 settings.rs module doc.
New issues: none Critical/Important. Minor: build-apk.sh:42 a missing APK makes unzip fail under pipefail with no message of its own (pre-existing, unchanged behaviour).
