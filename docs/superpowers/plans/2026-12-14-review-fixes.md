# Review fixes (2026-12-14) Implementation Plan

> **Note (2026-12-15):** the Android library moved to its own crate. Where this plan says
> `cargo apk check -p bankstander --lib`, run `cargo apk check -p bankstander-android` now.

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** fix the bugs, risks and structural issues found by the second whole-codebase review of the osrs-sync editor (2026-12-14).

**Source:** the user, 2026-12-14: "make a fix plan and fixes from the reviews". This follows the review "subagent driven" against their lens list, and their answers to its questions.

**Findings:**
- **Where they are:** `.superpowers/review-2026-12-14/`, which git ignores, so read them in the worktree.
  - `00-summary.md` gives each finding an ID (I1–I7, M1–M17, N1–N7) and records the user's answers.
  - `01`–`06` are the full per-lens reports, with locations, failure scenarios and suggested fixes.
- **How to use them:**
  - Each task lists the IDs it owns. A finding's suggested fix is the starting point, not a mandate.
  - Verify each finding against the code first and fix the root cause.
  - If a finding turns out wrong, say so in the report with evidence and skip it.

**Binding specs:**
- `docs/superpowers/specs/2026-12-02-bankstander-design.md`
- `2026-12-02-bankstander-theme-design.md`
- `2026-12-03-bankstander-accounts-design.md`, with its addenda

Behaviour the specs fix must not change unless a task says so. A task that changes specified behaviour or adds user-facing wording records it in a new **"Addendum (2026-12-14): review fixes"** at the end of the accounts spec, wording verbatim.

**Tech stack:** Rust 2021 workspace (egui/eframe 0.35, winit 0.30, ureq 2, chrono), Android APK via cargo-apk with a Java helper, desktop on Windows.

## Global Constraints

- **Never lose user data.** Every write that replaces a game or copy file is backed up first, as today. A refusal changes nothing on disk.
- **A failed check is an error, never "missing"** (lessons: "List strictly before deleting").
- **Phone:**
  - Every file operation goes through `su` (RootFs). Keep `sh_quote` for every interpolated value.
  - Root scripts must run under mksh/toybox: no bash-isms, no GNU-only flags.
  - The user's only device runs **KernelSU Next + susfs** (not Magisk).
- **Privacy:** no real Jagex account ids or display names in git, ever (fixtures use "Test Main"/"Test Alt"). Logs never contain user-typed text (`fail_private`).
- **Wording rule** (spec addendum 2026-12-07): buttons that add something start with "+"; "…" only on labels that open a confirmation or a choice.
- **Tests:**
  - Each behaviour fix gets a test that fails without it. Watch it fail first.
  - No fixed sleeps (`test_support::wait_until`).
  - The layout test passes at all 3 sizes.
- **Commands** (from the worktree root):
  - `cargo test --workspace` must pass before every commit.
  - After touching root scripts: `cargo test -p osrs-sync -- --ignored sh_`.
  - After touching Android-only code (`android.rs`, `AndroidUi.java`, `cfg(target_os = "android")`): `cargo apk check -p bankstander --lib`, in the README's build environment. If that environment isn't available, say so in the report.
  - `cargo clippy --workspace --all-targets` adds no new warnings.
- **Git:**
  - One commit per task on branch `worktree-review-fixes-2026-12-14`, message in the repo's style ("Verb the thing (T<n>)").
  - No attribution lines. Stage only the paths you mean.
  - The repo has no remote: don't push.
- **Notices:** a dependency change regenerates the notices with `cargo about generate about.hbs | tr -d '\r' > THIRD-PARTY-NOTICES.txt`.

## Controller rulings

- **Q1 (KernelSU Next):** I3 is the top fix.
- **Q2 (cloud backup "handy"):**
  - Drafts still move to `no_backup/`: Auto Backup would not cover the sync folder anyway.
  - A cloud-backup feature for the sync folder is out of scope. The README's Known limits gets a line suggesting a folder-sync app on `Documents/bankstander/`.
- **Q3 (no real ids in git):** history was checked clean. `.gitignore` gets `removed-accounts.txt` and `backup-retention.txt` (T9).
- **Q4 (empty account name, user doesn't know):** `with_name_of` mirrors the target's name record exactly.
  - Target parses and has a name: copy it byte for byte (as today).
  - Target parses but has no name record: leave the record out.
  - Target exists but can't be parsed: refuse that account.
  - Target has no file at all: unchanged (empty name; existing test `with_name_of_no_target_is_empty_name`).
- **Q5 (cut-short swap files):** a swap file is damaged when its first line isn't `1` or its bytes don't end in `\n`. All 67 real files on the PC pass this. Push refuses such a copy; Pull doesn't copy such a game file, using the existing "looked mid-write" handling.
- **I1 (conflict detection), design:** `current/<key>/synced.txt` records, per file, the content hash of the game file and of the copy as they were after the last successful Pull or Push of that file.
  - Line format: `<file name> <game hash hex> <copy hash hex>`. The hash is `osrs_sync::content_hash`, a 64-bit FNV-1a; no new dependency.
  - **Push warns** in its confirm when a target's game file differs from its recorded game hash and from the bytes being pushed.
  - **Pull asks** (new confirm, only when there is something to say) when a copy differs from its recorded copy hash and from the game file.
  - No record means no warning (first run).
  - Save and Restore don't touch the record: they are the edits the warnings protect.
  - A cross-account push updates only the target's game hash.
- **I2 (drafts):** one draft per source, not one draft at a time.
  - Files are `drafts/<16 hex of hash(source)>.bin`, plus the legacy `draft.bin`, read once.
  - At start, the drafts are offered one after another, oldest first. Cancel keeps all that remain.
  - A new draft replaces only its own source's draft. Save and Discard remove only their source's draft.
- **Desktop close during a job (M5):** cancel the close, show "Waiting for <op> to finish…", and close when the job ends. No question. (superseded: the note became "Will close when this finishes: <label>", the job's busy line as <label>; see the spec addendum, T9.)
- **M15 (two ways to report missing root):** not unified; it needs a UX decision. Document the two forms on `Refused::NoRoot` (T13).
- **Out of scope:**
  - Needs a device or user check: M14 (per-device prefs records), M18 (fontScale).
  - N4 (cargo-apk deprecation): noted only.
  - N5 (idle repaint): a deliberate trade-off.
  - Draft time in UTC: only with a draft format bump.
  - Splitting the `Fs` trait.

---

### Task T1: An unkillable root shell can't hang a job (KernelSU)

**Findings:** I3.

**Files:** `crates/osrs-sync/src/rootshell.rs`, its test fakes, `sync-folder.md` (Notes), `README.md` (root section).

**Steps:**
- [ ] **Step 1:** Add a fake `Proc` whose `kill` does not stop it. Write failing tests:
  - `answer_times_out_when_kill_fails`: `Session::answer` returns `TimedOut` within the timeout + 1 s, and the session is `ended()`.
  - `end_and_drop_dont_block_when_kill_fails`: both return within their own bounds + 1 s.
- [ ] **Step 2:** Make `Proc::kill` return `bool` (killed or not). On failure, close the pipes and hand the child to a detached reaper thread that calls `wait()`; never wait inline after a kill. Keep the `Hung` latch semantics.
- [ ] **Step 3:** Update the docs:
  - Name KernelSU Next as the tested root, and note that a hung command now ends the job after the su timeout.
  - Add a device check to the docs/todo.md "still needs a device check" list: "a hung root command ends with a timeout on KernelSU Next".
- [ ] **Step 4:** Run tests, including `-- --ignored sh_`. Commit "Never wait on a root shell that can't be killed (T1)".

### Task T2: Push and Pull validate swap files and account names up front

**Findings:** M1, Q4, Q5.

**Files:** `crates/osrs-sync/src/ops.rs` (`damaged`, push pre-check and write loop, pull check), `crates/osrs-sync/src/accounts.rs` (`with_name_of`), spec addendum.

**Interfaces:** `with_name_of(src: &[u8], target_prefs: Option<&[u8]>) -> Result<Vec<u8>, FormatError>` keeps its signature. A target that exists but can't be parsed is now an `Err`.

**Steps:**
- [ ] **Step 1:** Write failing tests in `ops.rs` and `accounts.rs`:
  - `push_refuses_a_cut_short_swap_copy`: a copy with no final `\n`, and one with header `2`. Nothing is written for that account; the line names the file.
  - `pull_skips_a_cut_short_game_swap_file`: the copy is unchanged and the line uses the mid-write wording.
  - `push_from_other_account_is_all_or_nothing_on_unknown_prefs`: source prefs with an unknown record type, `PushSource::From`. Neither swap file is written.
  - `with_name_of_keeps_missing_name_missing`: the target parses but has no 0x0234; the result has no 0x0234.
  - `with_name_of_refuses_unreadable_target`.
- [ ] **Step 2:** Implement:
  - In `damaged`, use the Q5 rule for swap kinds.
  - In the push pre-write check, compute the `with_name_of` result for Preferences2 when `from != t`, and fail the whole target before any write.
  - `with_name_of`: apply the Q4 rule.
- [ ] **Step 3:** Add the new or changed wording to the spec addendum. Run tests. Commit "Check swap files and account names before writing (T2)".

### Task T3: Drafts: one per source, retried after I/O errors, kept out of Android backups

**Findings:** I2, M4, M8.

**Files:**
- `crates/bankstander/src/drafts.rs` (`dir_for`, `Keeper::{load, flush, forget, remove, adopt}`)
- `crates/bankstander/src/ui/sync/dialogs.rs` (start-up question, queue)
- `crates/bankstander/src/ui/sync/mod.rs` (`draft_ask` → queue)
- `crates/bankstander/src/app_drafts_tests.rs`
- the spec: replace "There is one draft at a time; a new draft replaces the old one" with the I2 ruling

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - `cancel_keeps_the_draft_when_another_source_is_edited`: draft A from an earlier run; Cancel; open source B, edit, flush. A's file still exists, and the next start offers A then B.
  - `a_new_draft_replaces_only_its_own_source`.
  - `save_removes_only_its_own_draft`.
  - `legacy_draft_bin_is_offered_and_then_removed`.
  - `failed_draft_write_is_retried_on_next_flush`: write fails once (read-only dir or injected failure), then the next `flush` for the same revision writes. No `.tmp` is left after the failure.
  - `android_drafts_live_in_no_backup`: `dir_for` given an Android-style cache dir returns `<data>/no_backup/drafts`; desktop is unchanged. Update `drafts_folder_is_beside_the_apps_cache_only` to match.
- [ ] **Step 2:** Implement the I2 ruling.
  - In `flush`, set `last` only on success or on the encode-error path, and remove the temp file on failure.
  - On Android, `load` also reads the old `<data>/drafts` folder, so existing drafts aren't lost; new drafts go only to `no_backup/drafts`.
- [ ] **Step 3:** Run tests and `cargo apk check -p bankstander --lib`. Commit "Keep a draft per source and never drop one silently (T3)".

### Task T4: Failed checks are errors everywhere (R1 gap), and so is an unreadable removed list

**Findings:** M2, M3.

**Files:**
- `crates/osrs-sync/src/fs.rs`: `Fs::is_dir` changes to `fn is_dir(&self, p: &Path) -> io::Result<bool>`. Update LocalFs, MemFs, RootFs and all callers.
- `crates/osrs-sync/src/accounts.rs` (`discover`), `ops.rs` (`existing`, `write_target`, `status_for`, pull/push), `removed.rs`.
- `crates/bankstander/src/ui/sync/mod.rs`: status display shows "couldn't check: <why>" instead of "missing".

**Interfaces:**
- Produces `pub struct Discovered { pub accounts: Vec<AccountId>, pub failed: Vec<(Place, String)> }`, returned by `discover`.
- `StatusRow` file fields become `Result<Option<FileInfo>, String>`.
- Pull, Push and status read `removed-accounts.txt` with `removed::try_read`.

**Steps:**
- [ ] **Step 1:** Write failing tests with a MemFs that can inject an error per path:
  - `delete_account_fails_when_the_copy_check_fails`: the line is a failure, and the removed line is kept.
  - `status_shows_a_failed_check_not_missing`.
  - `pull_reports_a_profile_whose_listing_failed`.
  - `pull_fails_when_removed_list_is_unreadable`: nothing is pulled.
  - The same for push.
- [ ] **Step 2:** Implement.
  - Lenient call sites must say why they are lenient in a comment, or become strict.
  - `StatusRow::dir_found` may be deleted here (nothing reads it).
- [ ] **Step 3:** Add the wording to the spec addendum. Run tests, including `--ignored sh_`. Commit "Treat failed checks as errors in status, delete and pull (T4)".

### Task T5: Backup listings cost one root command per folder

**Findings:** I4, I5, plus the `Vec::contains` quadratic in `retention::apply`.

**Files:** `crates/osrs-sync/src/fs.rs` (new trait method), `rootfs.rs` (script + parser), `backup.rs` (`list_backups`, `backups_newest_first`), `retention.rs` (`list_strict`, `delete`, `apply`), `accounts.rs` (`read_names`, `accounts_with_backups`), `crates/bankstander/src/ui/sync/mod.rs` (Delete dialog's `part`).

**Interfaces:**
- Produces in `fs.rs`:
  - `pub enum EntryKind { File, Dir, Other }` (a symlink is `Other`)
  - `pub struct Entry { pub name: String, pub kind: EntryKind, pub size: u64 }`
  - `fn list_entries(&self, dir: &Path) -> io::Result<Vec<Entry>>`
- The `list_entries` contract:
  - A missing dir is `Err(NotFound)`.
  - Any stat failure is an error, never a dropped entry.
  - The default trait implementation is built from `list_dir` + `info` + `is_dir`. LocalFs (`read_dir` + `symlink_metadata`), MemFs and RootFs (one script) override it.

**Steps:**
- [ ] **Step 1:** Add a call-counting `Fs` wrapper in tests. Write failing tests:
  - `list_backups_makes_constant_root_calls` (N = 300 files → at most 2 calls).
  - The same for `retention::preview` and `read_names` with nameless prefs backups (at most 5 reads).
  - `retention_delete_does_not_check_is_dir`.
  - RootFs parser tests: names with spaces, a newline in a name doesn't corrupt its neighbours, symlink → `Other`, a stat failure → error.
  - A `sh_` ignored test running the real script.
- [ ] **Step 2:** Implement:
  - Use `list_entries` at every listed site.
  - `read_names` falls back to the newest 5 preferences2 backups, lazily.
  - `retention::delete` drops the `is_dir` before `remove_file`; the script already refuses non-plain files.
  - `apply` filters with a `HashSet<&Path>`.
- [ ] **Step 3:** Run tests, including `--ignored sh_`. Commit "List backup folders in one root command (T5)".

### Task T6: Backup and restore integrity

**Findings:** M6, M7, N1.

**Files:** `crates/osrs-sync/src/ops.rs` (`restore_files`, `SaveTarget::for_folder`), `backup.rs` (`BackupTo::free`, `parse`).

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - `restore_twice_makes_no_duplicate_backup`: the second run says "Unchanged" and writes nothing.
  - `folder_named_like_an_account_backs_up_apart`: `Desktop/u0-123` → `osrs_backups/folder-u0-123/`. A digits-only folder keeps today's `pc-<digits>` (it is the PC game folder).
  - `two_saves_in_one_second_get_different_rounds`: different kinds.
  - `parse_rejects_leading_zero_round_and_second_60`.
- [ ] **Step 2:** Implement:
  - Restore drops files whose copy already holds the set's bytes.
  - `for_folder` uses `folder-<name>` when `AccountId::from_key(name)` is `Some` but the parent isn't `current`.
  - `free` treats a round as taken if any UTC backup in the dir has that `(at, round)`.
  - `parse` rejects `_0…` rounds and seconds ≥ 60.
- [ ] **Step 3:** Run tests, then update the spec addendum (the `folder-` name). Commit "Make restore idempotent and keep backup sets apart (T6)".

### Task T7: Warn before Push or Pull overwrites changes made since the last sync

**Findings:** I1.

**Files:**
- New `crates/osrs-sync/src/synced.rs` (record read/write, `content_hash`)
- `ops.rs` (pull, pull_pc, push, push_pc update the record; new conflict checks)
- `crates/bankstander/src/ui/sync/mod.rs` (push confirm lines; Pull runs a check job, then asks only if needed)
- `crates/bankstander/src/app_accounts_tests.rs`
- the spec addendum

**Interfaces:**
- Produces in `synced.rs`:
  - `pub fn content_hash(b: &[u8]) -> u64` (FNV-1a 64)
  - `pub struct Conflict { pub account: AccountId, pub kind: FileKind, pub side: Side }`, with `pub enum Side { Game, Copy }`
- Produces in `ops.rs`:
  - `pub fn push_conflicts(fs: &dyn Fs, l: &Layout, targets: &[AccountId], src: &PushSource) -> Result<Vec<Conflict>, Refused>`
  - `pub fn pull_conflicts(fs: &dyn Fs, l: &Layout, accounts: &[AccountId]) -> Result<Vec<Conflict>, Refused>`
- The record lives at `current/<key>/synced.txt` (format in the I1 ruling). An unreadable or damaged record counts as no record. Write it atomically.

**Steps:**
- [ ] **Step 1:** Write failing tests (osrs-sync, MemFs):
  - `pull_then_game_edit_flags_push`.
  - `pull_then_copy_save_flags_pull`.
  - `no_record_no_conflict`.
  - `push_updates_record_so_next_push_is_quiet`.
  - `cross_account_push_updates_only_target_game_hash`.
  - `damaged_record_is_ignored`.
- [ ] **Step 2:** Write failing UI tests (kittest):
  - The push confirm names "<label>: <file> changed in the game since the last sync; pushing replaces those changes".
  - Pull with a copy conflict shows a confirm with "Pull" and Cancel, and Cancel writes nothing.
  - Pull with no conflict runs without a confirm, as today.
- [ ] **Step 3:** Implement the I1 ruling. Make sure `synced.txt` is ignored by every listing of `current/<key>/` that expects game files only.
- [ ] **Step 4:** Add the wording to the spec addendum and a README paragraph. Run tests and the layout test. Commit "Warn before sync overwrites changes made since the last sync (T7)".

### Task T8: Sync folder guard, ignore rules and docs

**Findings:** the nested `current/current` folder (summary "New finding"), Q3, M17.

**Files:** `crates/osrs-sync/src/layout.rs`, the desktop folder pick in `crates/bankstander/src/ui/sync/mod.rs`, `.gitignore`, `sync-folder.md`, `README.md` (Known limits: cloud backup line per Q2).

**Interfaces:** produces `pub fn sync_root_for(picked: &Path) -> PathBuf` in `layout.rs`. It returns the parent when `picked`'s name is `current` or `osrs_backups`, else `picked`.

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - Unit tests for `sync_root_for`.
  - A UI test: picking `<sync>/current` uses `<sync>` and shows the note "Using <sync>: <picked> is inside the sync folder.".
- [ ] **Step 2:** Implement the guard.
  - Add `removed-accounts.txt` and `backup-retention.txt` to `.gitignore`, with a comment: real account ids.
  - In `sync-folder.md`, add `backup-retention.txt` to the tree and the copy-back guidance, plus a KernelSU Next note.
- [ ] **Step 3:** Run tests. Commit "Guard against a sync folder inside a sync folder; ignore account lists (T8)".

### Task T9: Desktop: wait for a running job on close, screen reader, log file

**Findings:** M5, I6, M10.

**Files:** `crates/bankstander/src/app.rs` (close handling), `lib.rs` (`run_desktop`: logger), `Cargo.toml` (desktop-only eframe `accesskit` feature), `THIRD-PARTY-NOTICES.txt`, `README.md:188-190`.

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - `close_while_busy_waits_then_closes` (kittest): close requested during a gated job → `CancelClose` and the note are shown; open the gate → the viewport closes.
  - Logger tests on a temp dir: writes Info and above; rotates to `log.old.txt` past 1 MB; never panics on an unwritable dir.
- [ ] **Step 2:** Implement:
  - The M5 ruling. (superseded wording: "Will close when this finishes: <label>", not "Waiting for <op> to finish…".)
  - A small `log::Log` impl (no new dependency) writing to `<desktop data dir>/log.txt`, the same base folder as desktop drafts. Installed only on desktop.
  - Add `"accesskit"` to the `cfg(not(target_os = "android"))` eframe features, and check `cargo tree` shows `accesskit_windows`.
  - Regenerate the notices, and adjust `about.toml` only if a new licence appears (report it).
- [ ] **Step 3:** Update the README (screen reader on desktop, log file location). Run tests and `cargo apk check -p bankstander --lib`. Commit "Desktop: finish jobs before closing, screen reader, log file (T9)".

### Task T10: Long backup lists stay fast and readable

**Findings:** M13, N6.

**Files:** `crates/bankstander/src/ui/sync/dialogs.rs` (Backups and Delete dialogs), `crates/bankstander/src/ui/widgets.rs` (a list dialog variant using `ScrollArea::show_rows`), `crates/bankstander/src/ui/sync/report.rs` (prune line), `crates/osrs-sync/src/retention.rs` (prune `Subject` carries count and date range).

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - Backups dialog with 2,000 sets: the shown strings are precomputed once per listing (assert through a counter, or by checking that no `set_time` call happens per frame), and the dialog renders.
  - The Delete dialog summarises the backups folder as "osrs_backups/<key>/: <N> backup files, <oldest> … <newest>".
  - The prune line reads "Deleted <N> old backups of <file>, <oldest> … <newest>", with the names logged, not shown.
- [ ] **Step 2:** Implement. Run tests and the layout test at all 3 sizes. Add the wording to the spec addendum. Commit "Keep long backup lists fast and short (T10)".

### Task T11: Hardening and reproducible builds

**Findings:** M9, N2, N3, M12, M11, plus the clippy warning.

**Files:** `crates/osrs-sync/src/fs.rs` (`tasklist`), `crates/osrs-items/src/lib.rs` and `crates/osrs-js5/src/openrs2.rs` (`.https_only(true)`), `deny.toml`, `rust-toolchain.toml`, `crates/bankstander/build.rs`, `README.md` (pre-commit routine), `crates/osrs-menus/src/archive.rs:27`.

**Steps:**
- [ ] **Step 1:** Write failing tests:
  - The tasklist program path is `%SystemRoot%\System32\tasklist.exe`. With no `SystemRoot`, the check is an error, which callers treat as "running".
  - build.rs helpers, unit-tested by extracting them into a pure function the build script and a test both use:
    - SDK platform = `android-<target_sdk_version>`, with a clear error if missing;
    - build-tools picked by numeric version, ignoring non-numeric names.
- [ ] **Step 2:** Implement:
  - `deny.toml`: `[licenses] allow` mirrors `about.toml` `accepted` with `confidence-threshold = 0.9`; `[sources] unknown-registry = "deny"`, `unknown-git = "deny"`. `cargo deny check` (all) passes.
  - `rust-toolchain.toml`: `channel = "1.100.1"`.
  - README: the pre-commit routine adds `cargo test -p osrs-sync -- --ignored sh_` and `cargo deny check`.
  - Fix the clippy warning.
- [ ] **Step 3:** Run tests, `cargo deny check`, clippy (0 warnings) and `cargo apk check -p bankstander --lib`. Commit "Harden lookups and pin the build (T11)".

### Task T12: Split ops.rs and break the ops/retention cycle (no behaviour change)

**Findings:** I7e.

**Files:** `crates/osrs-sync/src/ops.rs` → new `report.rs` (End, Subject, ReportLine, Report, Refused, why, shown, NO_ROOT), `delete.rs` (plain_root … delete_account, DeleteParts, DeletePlan, and_list), `restore.rs` (check_set, restore*). Tests move with their code. `lib.rs` re-exports stay identical.

**Steps:**
- [ ] **Step 1:** Move the code mechanically. `retention.rs` imports from `report`, not `ops`.
- [ ] **Step 2:** The test count is unchanged (compare `cargo test -p osrs-sync` totals before and after). Commit "Split ops.rs into report, delete and restore (T12)".

### Task T13: osrs-sync API: private modules, dead code, one wording owner, one atomic write

**Findings:** I7c, I7b, M16 (`Report::ok`, write_atomic copies), M15 (doc only), N7 (`NOT_A_SETTING`, the backup.rs doc link).

**Files:** `crates/osrs-sync/src/lib.rs` and every module, `crates/bankstander/src/ui/sync/report.rs`, editor call sites building `ReportLine` literals, `drafts.rs`, `icons.rs`, `herb_labels.rs`.

**Interfaces:**
- Produces:
  - `pub fn Subject::text(&self, base: &Path, label: &dyn Fn(&AccountId) -> String) -> String` in osrs-sync, the one owner of every subject sentence. ops fills `ReportLine.text` with key labels; the editor calls it with display labels.
  - `pub fn Report::ok(&mut self, text: impl Into<String>)`.
  - `pub fn osrs_sync::write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()>`, including `create_dir_all` and the Unix folder sync.
- Modules become private. lib.rs re-exports exactly what the editor uses.

**Steps:**
- [ ] **Step 1:** Make the modules private, then delete everything rustc flags as dead. Name each deletion in the report; expected: `status`, `discover_kept`, `dir_found` if still present, the `account_name` re-export, the unused rootfs `pub`s.
- [ ] **Step 2:** One wording owner: delete the editor's copies and the duplicate `and_list`. The existing UI wording tests must pass unchanged; that proves the shown wording didn't change.
- [ ] **Step 3:** Make `Report::ok` public, replace the literals, and use `write_atomic` from drafts, icons and herb_labels.
  - Document the two missing-root forms on `Refused::NoRoot`.
  - Build `NOT_A_SETTING` from `MIN_KEEP`, and fix the doc link.
- [ ] **Step 4:** Run tests, clippy and `cargo apk check -p bankstander --lib`. Commit "Make osrs-sync private, one owner for report wording (T13)".

### Task T14: Domain logic out of the UI, and small structure fixes

**Findings:** I7a, I7d, M16 (sort order, `Workspace`, `SyncOp`, button names), N7 (the removed-file contract).

**Files:** `crates/osrs-sync/src/removed.rs`, `layout.rs`, `crates/bankstander/src/ui/sync/mod.rs`, `session.rs`, `drafts.rs`, `android.rs`/`lib.rs`.

**Interfaces:**
- Produces in `removed.rs`:
  - `pub enum BringBack { Ask { keep: Keep, doomed: Vec<retention::Backup> }, Done(Report) }`
  - `pub fn remove(fs: &dyn Fs, l: &Layout, a: &AccountId) -> Report`
  - `pub fn bring_back(fs: &dyn Fs, l: &Layout, a: &AccountId, confirmed: Option<&[PathBuf]>) -> BringBack`
- Produces in `layout.rs`:
  - `pub fn Layout::has_sync_dir(&self) -> bool`
  - `pub fn AccountId::order_key(&self) -> (Place, usize, &str)`

**Steps:**
- [ ] **Step 1:** Move the bring-back rules into `MemFs` tests next to `removed.rs`, failing first against the new functions:
  - bring back reads the setting strictly;
  - a failed check stays removed;
  - the confirm deletes only what it showed;
  - no root → a failed line.

  Keep one UI test for the confirm wiring.
- [ ] **Step 2:** Implement and slim the UI closure to map results to `Job`s. Then:
  - use `has_sync_dir` at the five sites;
  - use `order_key` at the four sort sites;
  - move `Workspace` to `session.rs`;
  - move the restart helpers next to their caller (Android);
  - add `enum SyncOp`, with `SaveThen` taking `SyncOp` (no `unreachable!`);
  - rename the local button helpers;
  - add a sentence in the `removed.rs` doc: unknown lines are dropped on write.
- [ ] **Step 3:** Run tests and `cargo apk check -p bankstander --lib`. Commit "Move Remove and Bring back into osrs-sync; tidy structure (T14)".

### Task T15 (controller): Final review and bookkeeping

- [ ] A whole-branch review by a fresh reviewer against this plan and the findings. Fix the wave it finds.
- [ ] `docs/todo.md`: tick tasks and add a Review section. Add `docs/lessons.md` entries for anything learned (e.g. KernelSU kill semantics).
- [ ] Final checks:
  - `cargo test --workspace`
  - `cargo test -p osrs-sync -- --ignored sh_`
  - `cargo clippy --workspace --all-targets`
  - `cargo deny check`
  - `cargo apk check -p bankstander --lib`
- [ ] Report to the user. List the device checks to run on KernelSU Next: hung-command timeout, the `list_entries` script on toybox, drafts in `no_backup`, and the Pull/Push warnings.

## Review Focus

- **Root shell:**
  - A root command that never returns on KernelSU Next ends the job after the su timeout, and the next job works (T1).
  - toybox `stat` and mksh run the new listing script, including names with spaces (T5; the `sh_` test runs only bash, so this goes to the device list).
- **Data safety:**
  - A game update that changes `preferences2.dat`'s format must never leave an account half pushed (T2).
  - Two drafts from different sources survive a restart in either order (T3).
- **Sync warnings:** the first Pull/Push after upgrading has no `synced.txt`, so no warning fires and nothing breaks (T7, `no_record_no_conflict`).
