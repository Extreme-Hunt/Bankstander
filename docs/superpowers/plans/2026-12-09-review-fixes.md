# Review fixes (2026-12-09) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** fix the bugs, risks, smells and dead code found by the six-perspective review of the osrs-sync editor.

**Source:** the user, 2026-12-09: "review the osrs-sync editor from different coding concerns/perspectives … fix bugs, code smells, best practices, and dead code if needed".

**Findings:** `.superpowers/review-2026-12-09/0{1..6}-*.md`. They are git-ignored, so read them in the worktree.
- Each task below lists the finding IDs it owns. The finding's **Fix** line is the starting point, not a mandate.
- Verify each finding against the code first, and fix the root cause.
- If a finding turns out wrong, say so in the report with evidence and skip it.

**Binding specs:** `docs/superpowers/specs/2026-12-02-bankstander-design.md`, `2026-12-02-bankstander-theme-design.md` and `2026-12-03-bankstander-accounts-design.md`. They include the user's decisions. Behaviour the specs fix must not change unless a task says so.

## Global Constraints

- **Never lose user data.** Every write that replaces a game or copy file is backed up first, as today.
- **Refusal wording:** a refusal changes nothing on disk.
- **Phone:** every file operation goes through `su` (RootFs). Keep `sh_quote` for every interpolated value.
- **Wording rule** (spec addendum 2026-12-07 evening):
  - Buttons that add something start with "+".
  - Use "…" only for labels that open a confirmation or a choice.
  - Search boxes read "Search …".
- **Tests:** egui_kittest harness tests and unit tests. The layout test must pass at all 3 sizes. Each behaviour fix gets a test that fails without it.
- **Common context** (build, test and APK commands, git rules) is in `.superpowers/sdd/2026-12-02-bankstander/common-12u-y.md`. Commit messages carry no attribution or session lines.

## Controller rulings

- **C4, P6, T12 (atomic writes):** write to a temporary file in the same folder, `fsync` where the platform allows, then rename over the target.
  - On the phone, keep the target's owner, group, mode and SELinux context.
  - A leftover temporary file from a crash is ignored by every listing and cleaned up on the next write.
- **C5 (validation):**
  - Push refuses a copy file that is empty, or that fails to parse as its known format. It names the file, and nothing is written for that account.
  - Pull keeps allowing a running game, as the specs say. Bytes that fail to parse are not copied: the line says the game file looked mid-write, and to try again after closing the game.
- **C9, F5 (backups):** skip a backup when the newest existing backup of that file has identical bytes. Never delete backups automatically. Pruning is a user decision, asked separately.
- **P5 (process kill loses edits):** not in this plan; it is a feature for the user to decide on.
- **S2 (real ids in git history):** the working tree may drop real ids from new or changed fixtures only where that is cheap. Rewriting history is the user's decision and is not in this plan.
- **S6 (chrono):** keep it. Drop ttf-parser only if skrifa covers its use without changing glyph output; the font tests must pass.
- **T3 (no CI):** the repo has no remote, so there is no CI. Add `rust-toolchain.toml` and/or `.cargo/config.toml` so the PATH pitfall can't bite, if that works with the user's setup; otherwise document it in the README.
- **T7 (TalkBack on Android):** out of scope. Note it in the README's known limits.
- **P10 (DST ordering):** keep local-time names. Fix the list order by sorting on (time, round) and, on ties, on the file's mtime.
- **Parked-item judgements in the findings** are accepted where the reviewer says so.

---

### Task R1: Safe file writes and root file access (osrs-sync fs layer)

**Findings:** C4, P6, T12, C6, P3, S1, S9, P4, P13, P14 (the `removed.rs` BOM).

**Scope:**
- `osrs-sync/src/{fs.rs,rootfs.rs,removed.rs}` and their tests.
- **Atomic writes:** LocalFs and RootFs.
- **`info` vs failed stat:** a failure is an error, never "missing". Callers decide, and Push/backup paths must never treat an error as missing.
- **Symlinks:** refuse to read, write, chown or delete through a symlink inside game or sync folders. Use `-h` and `--` where relevant, and check with `[ -L ]` in the same shell script as the operation, to avoid a check-then-use gap.
- **`path_str`:** don't rewrite the path.
- **su timeout:** a sensible per-command timeout (e.g. 30 s), reported as a clear failure.
- **P13:** detect a mount-master su that can't see the game's namespace (e.g. a probe of a known path), and fall back.

- [ ] **Step 1:** Write failing tests, unit tests on the script builders and interpreters plus MemFs/LocalFs tests:
  - an interrupted write leaves the old file
  - a stat failure is not missing
  - a symlink is refused
  - a timeout gives an error
  - a BOM is ignored
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite and commit.

### Task R2: Sync operations correctness (osrs-sync ops layer)

**Findings:** C2, C5, C7, C8, C9 (dedupe only), C10, M2, M3, T1, P10.

**Scope:**
- `osrs-sync/src/{ops.rs,backup.rs,accounts.rs,layout.rs}` and `osrs-formats` (C8).
- **Report lines:** carry the OS error text.
- **Logging:** add `log` lines for failures (the `log` crate is already used by the editor).
- **M2:** one function decides which folders a delete removes. The dialog shows its output, and the delete takes exactly that confirmed output.
- **M3:** the PC game-running guard moves into `save_profile`.

- [ ] **Step 1:** Write failing tests, one per finding.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite and commit.

### Task R3: Editor session safety and app robustness

**Findings:** P1 (Critical), C1, P2, C3, P11, T2, S10.

**Scope:**
- `bankstander/src/{session.rs,app.rs,ui/sync.rs,swaps_state.rs,ui/swaps.rs,icons.rs,text_input.rs,main.rs or lib.rs}`.
- **P1:** a finished Save or Open never discards edits made meanwhile. Re-check the session the way Restore, Delete and Remove do; keep the edits and say so in Results.
- **C1:** after Pull or Push, an open session on an affected copy or game folder is reloaded when clean. When dirty, Results says so, as Restore does.
- **P2:** jobs are polled every frame, whatever the tab.
- **C3:** swap names and options are validated as Windows-1252 at input, with a clear message. A save error never dumps file contents.
- **P11:** an icon worker panic marks the id failed.
- **T2:** install a panic hook that logs, to logcat on Android.
- **S10:** don't log raw user text.

- [ ] **Step 1:** Write failing tests (harness, plus unit tests).
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, commit, and build the signed APK.

### Task R4: One root shell per operation

**Findings:** F4, P12.

**Scope:**
- `osrs-sync/src/rootfs.rs`, plus its callers only if needed.
- Run an operation's file commands through one persistent `su` shell (a session reused across calls within one job, with framed output and exit codes), or batch them into one script, instead of one `su` process per call.
- Keep each command's semantics, quoting and timeouts from R1.
- The `Fs` trait stays as it is, unless a small addition clearly pays off.

- [ ] **Step 1:** Write failing tests:
  - framing and parsing of multi-command output, including binary file contents (base64 or length-prefixed)
  - error codes per command
  - a timeout mid-session
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, commit, build the signed APK, and report the spawn count before and after for status, save and pull.

### Task R5: Performance and resource use

**Findings:** F1, F2, F3, F6, F7, F8, F9, P15, F10, F11, F12, S3, S4.

**Scope:**
- **F1:** virtualise the swaps list with `show_rows` or an equivalent. Keep drag-to-reorder and the harness tests working.
- **F2, F3:** one shared HTTP client. The icon queue serves the newest requests first and drops ones no longer wanted.
- **F6:** search without per-item allocation. Suggestions are not quadratic.
- **F7:** the bank grid's per-item work is limited to visible cells.
- **F8:** start-up work runs off the UI thread where that's safe.
- **F9, P15:** when idle with a native field open, redraw at most every 250 ms.
- **F10:** fetch `caches.json` at most once a day, and ask before a large rebuild.
- **F11:** remember "no icon" on disk with a re-check after 7 days.
- **F12:** release profile with `lto = "thin"`, `codegen-units = 1` and `strip = "debuginfo"`. Check that the APK still builds and runs its start-up path.
- **S3:** validate the PNG before caching.
- **S4:** total deadlines and size and page caps.

- [ ] **Step 1:** Write failing tests where behaviour changes (queue order, caches, validation, deadlines), and record before/after numbers where possible.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, commit, and build the signed APK.

### Task R6: Platform and supply chain

**Findings:** P7, P8, P9, S5, S6 (ttf-parser), S7, S8, T14.

**Scope:**
- **P7:** the JNI bridge follows the current Activity.
- **P8:** `insets()` is read on the UI thread into a volatile, like the keyboard height.
- **P9:** `tasklist` runs with `CREATE_NO_WINDOW`.
- **S5:** `cargo update` the flagged crates.
- **S6:** drop ttf-parser if possible.
- **S7:** add a NOTICE or THIRD-PARTY file with the RuneLite-derived code's licence and a dependency licence list (e.g. `cargo about` if available; otherwise a generated list), and say where the APK shows it. A line in the About/build label area is fine.
- **S8:** the User-Agent is `bankstander/<version> (+<repo or project name>)`, with no personal data.
- **T14:** the build label marks a dirty tree.

- [ ] **Step 1:** Write failing tests where testable.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, `cargo deny check advisories`, commit, and build the signed APK.

### Task R7: Maintainability, dead code, docs, UX polish

**Findings:** M1, M4, M5, M6, M7, M8, M9, M10, M11, M12, M13, M14, M15, M16, T3, T5, T6, T8, T9 (only if cheap), T11, T13, T15.

**Scope:**
- **M1:** make modules `pub(crate)` and remove what turns out dead.
- **M5:** remove `experimental.rs` and its dead branches. All flags are true; keep the true-path behaviour.
- **M4:** word report lines in one place.
- **M8, M13:** split `ui/sync.rs` (report and dialogs) and `text_input.rs` (event bus vs widget), with no behaviour change.
- **M12, T13:** update the README, `sync-folder.md`, `docs/todo.md` and `docs/lessons.md`.
- **T5, T6:** wording.
- **T8:** contrast tweak within the theme spec's palette.
- **T11:** remove test sleeps.

- [ ] **Step 1:** Make changes in small, behaviour-preserving commits. The full suite passes after each.
- [ ] **Step 2:** Build the signed APK at the end.

### Task R8: Drafts of unsaved edits

**Findings:** P5. The binding spec is the accounts spec addendum "drafts, backup retention, clean history", section "Drafts of unsaved edits".

**Scope:**
- `bankstander/src/{session.rs,app.rs,ui/sync.rs}`
- a new `drafts.rs`
- the Android lifecycle hook: Rust's android-activity Pause/Stop main events, or the existing Java lifecycle callback

- [ ] **Step 1:** Write failing tests:
  - a draft round trip
  - a draft is written when dirty, never when clean
  - it is removed on Save and on Discard
  - the start-up dialog restores the edits as unsaved, on the same source
  - the "changed since" note
  - "Discard draft" deletes it
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, commit, and build the signed APK.

### Task R9: Backup retention

**Findings:** C9, F5 (the pruning part). The binding spec is the same addendum, section "Backup retention".

**Scope:**
- `osrs-sync`: a `retention` module that reads and writes the setting through `Fs`, plans prunes (a pure function listing what would be deleted), and prunes after backups.
- `bankstander/src/ui/sync.rs`: the setting and the confirm.

- [ ] **Step 1:** Write failing tests:
  - the minimum of 5 is enforced
  - pruning is planned per account and kind
  - the current operation's backups are never deleted
  - the confirm shows the counts and the date
  - Cancel keeps the setting
  - only parsed backups count
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite, commit, and build the signed APK.

### Task R10: Clean the git history (controller, after all merges)

- **Step 1:** Make a full backup: `git bundle create ../osrs-sync-before-clean.bundle --all`, outside the repo.
- **Step 2:** List the strings to scrub (account ids, in-game names) and the paths to drop (tracked real game files), using `git grep` and `git log --all --stat`.
- **Step 3:** Rewrite with `git filter-repo` if available, otherwise `git filter-branch`, on every branch including main. Replace the strings with neutral values and remove the paths.
- **Step 4:** Check that `git log --all -p` has no hit, the tests pass at HEAD, and main and the editor branch still line up.
- **Step 5:** Remove the worktree's stale refs, and tell the user the bundle's path.
