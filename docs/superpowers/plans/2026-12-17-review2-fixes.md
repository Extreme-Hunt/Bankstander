# Review round 2 fixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix or rule on every finding (5 Important, 78 Minor) of the second whole-codebase review, without changing what is already safe.

**Architecture:** Eight tasks, each one area of the code, in this order: the osrs-sync write path (the version rule moves to the write), the editor's version gating and save flow, the settings move out of the cache folder, drafts and logging, the Android build and the check gate, tests and the device checklist, UI and accessibility, then docs and structure-only refactors. A task that changes a signature fixes that function's call sites itself. Otherwise each file has one owner. The shared files are listed below, with the functions each task owns.

**Tech Stack:** Rust 1.100.1 (windows-gnu), egui/eframe 0.35, egui_kittest, cargo-apk 0.10 with NDK 26.3.11579264, POSIX sh/dash for the root-script tests, Python fontTools (one-off font subsetting).

**Spec:** `docs/reviews/2026-12-16-full-review-2.md` (finding ids as written there; the two "safe" findings named S1/S2 are called **Safe-S1/Safe-S2** here, the user area's S1–S5 **User-S1…User-S5**, and the safe area's two unnamed STILL OPEN items **Safe-open-logs** (account ids and paths in the logs) and **Safe-open-trust** (the sync folder is a trust boundary)). Earlier rulings: `docs/superpowers/rulings/2026-12-16-review-fixes-ledger.md`.

## Global Constraints

- Back up before every write: every game-file or copy write goes through `write_target` (backup first, never overwriting an existing backup).
- Atomic writes with a durable flush: temp file, flush, rename (`osrs_sync::write_atomic` on the desktop, `write_script_with` over `su`). App files (settings, drafts, logs excepted) use `write_atomic`.
- The game-closed check runs fresh before writing: `ensure_closed`/`check_closed` before the first read that decides a write, and again per push target (Task 1). `CachedFs` forgets everything at that check.
- Never change an unknown or unaccepted file version on push or save. Restore may change the version (it writes the account's own earlier file).
- UI checks only through `egui_kittest`, inside the app's own event queue. Never use OS-level input on the desktop.
- RED first: every behaviour change starts with a failing test that is run and seen to fail, for the stated reason, before the fix.
- `bash scripts/check.sh` is green at the end of every task.
- Never run `cargo fmt` (the tree is not rustfmt-formatted).
- Never commit Jagex data or screenshots: no `.superpowers/` content, no PNGs from the shot tests, no built RuneScape fonts or menus.
- Phone layouts stay unchanged unless a finding requires a change (U2, U3, User-S5 and V-7 do; each says what changes).
- Commits have no attribution lines. Add files by explicit path; never `git add -A`.
- Finding rulings use the form **Ruling: what — why — cost**.

## Review Focus

1. A save whose target file changed version (or became another file) while a dialog was open must be refused at the write, with the file left as it is. Pinned in Task 1: `save_never_writes_over_another_version`; in Task 2: `keep_my_edits_after_a_version_change_is_refused`.
2. A settings file written by a newer build (an unknown key, a new Interface-size step, a new font value) must keep every other setting, and the unknown lines must be written back. Pinned in Task 3: `display_settings_keep_unknown_lines_and_other_keys`.
3. Upgrading with `display.txt`/`versions.txt` still in `<cache>/fonts/` must keep them, and Android "Clear cache" must not reset them afterwards. Pinned in Task 3: `settings_move_out_of_the_cache_folder_once`.
4. Full storage on the phone: a draft that can't be written must be shown, once. Pinned in Task 4: `a_draft_that_cannot_be_written_shows_one_toast`.
5. A copy to several accounts while the user starts the game must stop writing at the next target. Pinned in Task 1: `push_checks_the_game_before_each_target`.

## Shared files (function-level ownership)

Tasks run in order, 1 to 8. Where two tasks touch one file, they own different functions:

| File | Task: what it owns |
|---|---|
| `crates/bankstander/src/session.rs` | 1: `save` (passes the versions), `changed_on_disk`. 2: `load` messages, versions fields, `read_only`/`editable`/`version_clash`/`merge_with_disk`/`apply_edits` gating, history hand-over. 8: moving the tests that import `ui::*` with S2-10. |
| `crates/bankstander/src/controller/jobs.rs` | 1: `sync_op` report merge, the `list_backups` call at :245. 4: `spawn_job` panic text, the finished-job log line. |
| `crates/bankstander/src/controller/mod.rs` | 1: the `last_backup` line at :675. 3: `fonts_dir` → `settings_dir`, `Outcome.labels`, the toast imports. |
| `crates/bankstander/src/controller/poll.rs` | 2: the "no longer kept" branch. 4: `replace`'s note. |
| `crates/bankstander/src/drafts.rs` | 3: `Draft::parse` (unknown keys). 4: `Keeper::flush` failure reporting. |
| `crates/bankstander/src/app.rs` | 3: settings wiring (`styled`, `apply`). 4: `catch_unwind` log text. 7: Android zoom, the build offer. 8: the `Display`/`MenusState`/`ItemsState` structs and the `layout` split (moves only). |
| `crates/bankstander/src/ui/settings.rs` | 4: "Copy log". 7: Display section rows. |
| `crates/bankstander/src/ui/widgets.rs` | 3: `DragHold` moves out. 7: menu key, `option_row` focus ring. 8: the file split (moves only). |
| `crates/bankstander/src/ui/swaps.rs` | 7: row accessible name, `line_key`. 8: moving `Edit`/`OptEdit`/`apply_edit` out. |
| `crates/bankstander/src/ui/bank/mod.rs`, `ui/ground.rs` | 7: tag menu, focus rings, named constants. 8: moving `Op`/ground commands out. |
| `README.md`, `docs/todo.md`, `docs/superpowers/specs/*` | 8 only. Tasks 1–7 put no text there; Task 8 lists every paragraph they need. |

---

### Task 1: osrs-sync write path — the version rule at the write, and the sync's own fixes

**Findings:** S2-1 (Important), W-1, W-3, W-5, W-8, W-9, W-10, E3, V-8, E7, S2-7, S2-8, S2-9, Safe-open-logs.

**Files:**
- Modify: `crates/osrs-sync/src/{versions,ops,restore,accounts,backup,cache,delete,synced,report,removed,retention,rootfs,fs,lib}.rs`
- Modify (call sites only): `crates/bankstander/src/session.rs` (`save`, `changed_on_disk`), `controller/jobs.rs` (`sync_op`, :245), `controller/mod.rs` (:675), and the editor's `push`/`pull_account` callers.
- Test: the `#[cfg(test)]` modules of those osrs-sync files.

**Interfaces:**
- Produces:
  - `pub enum VersionRule<'a> { Keep(&'a Versions), MayChange }` (osrs-sync `versions.rs`, re-exported).
  - `pub fn save_profile(fs: &dyn Fs, l: &Layout, target: &SaveTarget, files: &[(FileKind, Vec<u8>)], now: DateTime<Utc>, ok: &Versions) -> Result<Report, Refused>`
  - `pub(crate) fn write_to_game(fs, l, a, files: &[GameFile], now, rule: VersionRule, rep: &mut Report) -> Result<(), Refused>`
  - `pub fn push(fs, l, src: &PushSource, to: &[AccountId], kinds: &[FileKind], now, ok: &Versions) -> Result<Report, Refused>`, and `push_pc` the same. Task 7 passes the user's ticks; every other caller passes `&FileKind::ALL`.
  - `pub fn looks_damaged_at_rest(kind: FileKind, data: &[u8]) -> Option<String>`: `looks_damaged` without the "cut short" (no final newline) test.
  - `impl SaveTarget { pub fn needs_game_closed(&self, l: &Layout) -> bool }`: true for `Game`, and for a `Folder` that `l.is_pc_account_dir`.
  - `pub fn list_backups_strict(fs, l, a) -> Result<Vec<BackupSet>, String>` (Task 2 uses it).
  - `pub fn last_backup_at(fs, l, a) -> Option<DateTime<Utc>>`
  - `impl Report { pub fn append(&mut self, other: Report) }`
  - `pub fn log_safe(text: &str) -> String` (osrs-sync `report.rs`, re-exported): every account key `u<n>-<id>` shortened to `u<n>-…<last 4 digits>`. Task 4 uses it.

**Rulings:**
- S2-1. **Ruling:** the guard sits in `write_to_game` and in `save_files`' folder branch, on the game file (the `current/` mirror follows it). Under `Keep(ok)` a file is refused when the bytes on disk are not damaged (`looks_damaged_at_rest`) and their version differs from the new bytes (`!same_version`), or when `ok.check(kind, new)` fails. `MayChange` (restore only) skips the check. The guard runs before the backup and reuses the bytes `unchanged` reads (one read). The review's "minimum fix" in `resolve_conflict` is not added — why: the write-time rule covers that path and every future one — cost: one extra comparison per written file.
- W-3. **Ruling:** the missing final newline stays a "mid-write" sign only while the game may be writing. Copies, backups and game files read after `ensure_closed` use `looks_damaged_at_rest`. `pull_one` uses it when `running == Some(false)`. The editor's quiet check asks `fs.game_running()` only when a changed file fails only the newline test, and reloads it when the game is closed — why: Notepad-saved files are real, and a truncated read is only possible while the client runs — cost: one game check in that rare case.
- W-8. **Ruling:** the root temp file is `<dst>.osrs-tmp.$$` (the `su` shell's pid, unique between a stuck shell and a new one). A script never removes another shell's temp. The stale-temp clean-up in retention matches `<backup name>.osrs-tmp` with an optional `.<digits>` suffix — why: closes the tear without a lock file — cost: a shell killed mid-write leaves one stray temp in the game folder (the game ignores it).
- W-10. **Ruling:** `read_strict` returns `InvalidData` for a record that doesn't parse, and `record_synced` keeps it and adds a failed line "…synced.txt can't be read; kept as is". This reverses the 2026-12-16 ledger ruling ("stays overwritten") — why: the record's own doc says it keeps an unreadable record, and that ruling predates the per-file sync status that depends on it — cost: `damaged_record_is_ignored` becomes `damaged_record_is_kept_and_reported`.
- E3/V-8. **Ruling:** the probed `Flush` lives in `RootState` (`flush: Mutex<Option<Flush>>`), and `recheck()` clears it. "root writes flush with …" is logged once per process, when it is found — cost: none.
- E7. **Ruling:** `list_backups` groups through a `BTreeMap` keyed by `(at, round, utc)`, and `last_backup_at` takes the newest parsed name without building sets. `read_names` (N reads) stays — why: names are one small read per account, and the cost was the quadratic grouping — cost: none.
- S2-7. **Ruling:** `unusable_text` drops the editor instruction: "is version {v}, not accepted for editing yet". `Report::append` destructures `other` exhaustively (`let Report { lines, failures, prune_failures, record_failures } = other;`), so a new counter can't compile without being merged. The counters stay `pub` — why: the exhaustive pattern gives the safety at no churn across ~40 test sites — cost: Results no longer says where to accept a version (README covers it, Task 8).
- S2-8. **Ruling:** one form. `pull_account`, `push`, `push_pc`, `retention::apply` (now `-> Result<Report, Refused>`) and the `removed.rs` ops return `Err(Refused::NoRoot)` without root. The `Refused::NoRoot` doc lists one form. The editor shows `Err(NoRoot)` as a titled failed run through its existing `Refusal` path. Hand-built `NO_ROOT` lines in the editor go — cost: one signature change in retention.
- S2-9. **Ruling:** `set_removed` keeps the lines it can't parse, verbatim and in order, after the parsed ones — cost: none.
- Safe-open-logs. **Ruling:** every log line osrs-sync writes (`Report::fail`, `fail_private`'s logged text, the `retention.rs` and `rootfs.rs` log calls) goes through `log_safe`. Results keeps the full keys — why: the previous "fine as is" ruling predates P2 and V-6, which add more account lines to the log — cost: a log names an account by its last 4 digits.

- [ ] **Step 1: Write the failing tests (osrs-sync)**

```rust
// versions/ops tests (MemFs)
fn save_never_writes_over_another_version()      // disk entryswaps v2 clean, save v1 bytes with Keep(&Versions::default())
  // assert rep has a failed line containing "version 2"; fs.read(dst) == v2 bytes; no file in osrs_backups/<key>/
fn save_writes_over_a_damaged_file()             // disk "1\nWithdraw" (cut short) → written, backup made
fn save_refuses_an_unaccepted_version_it_would_write() // data v2, ok empty → failed line, disk unchanged
fn restore_may_change_the_version()              // backup v1 over game v2 → game == v1 bytes
fn push_checks_the_game_before_each_target()     // MemFs::set_running_after_writes(n = writes of target 1)
  // assert target 1 written, target 2 untouched, Err(Refused::GameRunning) or failed line "the game is running" for target 2
fn a_copy_without_a_final_newline_is_pushed()    // current/<key>/entryswaps.dat without final \n → pushed
fn a_game_file_without_a_final_newline_is_cut_short_while_the_game_runs() // pull_one running=Some(true) → "cut short"
fn pull_reports_a_failed_listing_not_log_in_first()  // fail_reads_under(u0 users root)
  // assert failed line starts "Could not read the accounts on" and contains "nothing was copied"; no "log in"
fn restore_reports_a_failed_listing()            // same, "nothing was restored"
fn delete_through_cached_fs_reports_a_folder_still_there() // CachedFs::new(MemFs with keep_dirs_on_remove(dir))
  // assert rep.failures == 1 and a line says the folder is still there
fn write_script_names_its_temp_per_shell()       // write_script_with(..) contains "t='/d/x.dat.osrs-tmp'.$$"
fn stale_per_shell_temps_are_removed()           // "<backup>.osrs-tmp.4242" aged 11 min → removed; "<game>.osrs-tmp.1" in game folder untouched
fn damaged_record_is_kept_and_reported()         // synced.txt = b"garbage" → after push, bytes unchanged, a failed line names synced.txt
fn last_backup_at_matches_list_backups_first()   // 3 sets incl. legacy local names → equal
fn list_backups_groups_by_instant_and_round()    // the existing grouping cases, through the map
fn report_append_keeps_every_counter()           // append(Report{failures:1,prune_failures:1,record_failures:1,..}) → all 1
fn no_root_is_refused_by_every_op()              // set_root(false): pull_account, push, push_pc, retention::apply, removed ops → Err(Refused::NoRoot)
fn set_removed_keeps_lines_it_cannot_read()      // file "u0-1\nzz-new-place-9\n" → set_removed(u10-2) → both old lines still there
fn logged_lines_shorten_account_keys()           // log_safe("u0-1234567890123456789: x") == "u0-…6789: x"; test_log after rep.fail has no 19-digit run
```
(`sh_flush_probe_runs_once_per_state`, ignored like the other `sh_` tests: two writes through one `RootState` with a counting launcher → one probe script; after `recheck()` → a second.)
New MemFs test helpers: `set_running_after_writes(n: usize)` and `keep_dirs_on_remove(prefix: &str)`.

- [ ] **Step 2: Run them and watch them fail**

Run: `cargo test -p osrs-sync --lib -- save_never_writes push_checks_the_game a_copy_without pull_reports restore_reports delete_through_cached write_script_names stale_per_shell damaged_record last_backup_at report_append no_root_is_refused set_removed_keeps logged_lines`
Expected: FAIL. Missing items don't compile (`VersionRule`, `last_backup_at`, `Report::append`, `log_safe`, the helpers). The rest fail on their assertions (a v1 file written over v2, the "log in" text, "Deleted", the fixed temp name).

- [ ] **Step 3: Implement**
- `versions.rs`: `VersionRule`; `pub(crate) fn version_guard(rule: VersionRule, kind: FileKind, disk: Option<&[u8]>, new: &[u8]) -> Result<(), String>`. The text: `"{name} is version {disk_v} on disk and the edits are version {new_v}; it was not written over"`, or `unusable_text`.
- `ops.rs`: `looks_damaged_at_rest`; `SaveTarget::needs_game_closed`; `write_to_game(.., rule, ..)` reads the destination once (`read_if_there`), then guard → unchanged → backup → write. `save_files` folder branch the same. `push_to` calls `ensure_closed` before each target; on refusal it adds a failed line "{key}: not copied: the game is running" and stops. `push`/`push_pc` take `kinds`. `pull_account` checks `discovered.failed` for `a.place`. `unusable_text` rewording. `record_synced` keeps an unreadable record. NoRoot → `Err`.
- `restore.rs`: `MayChange`; check `discovered.failed`; NoRoot → `Err`.
- `cache.rs`: `remove_dir_all` Ok → `m.forget(p)` (as on error), so `is_dir` asks the inner Fs.
- `rootfs.rs`: `t=<quoted d.osrs-tmp>.$$`; `RootState.flush`; `write` reads and stores the flush through `self.shell().state`.
- `retention.rs`: the temp match accepts `.osrs-tmp` and `.osrs-tmp.<digits>`; `apply -> Result<Report, Refused>`; log through `log_safe`.
- `synced.rs`: `read_strict` → `Err(InvalidData)` on a parse failure.
- `backup.rs`: map grouping, `last_backup_at`, `list_backups_strict` (as `entries_strict`: a listing error is `Err("Could not read the backups in {dir}: {why}")`).
- `report.rs`: `append`, `log_safe`, one-form NoRoot doc.
- `removed.rs`: keep unparsed lines.
- Editor call sites: `Session::save` passes `self.versions` (the `Versions` Task 2 stores; until then `self.accepted.versions()`). `changed_on_disk` per the W-3 ruling. `sync_op` and `pull_side` use `append`. `jobs.rs:245`/`mod.rs:675` use `last_backup_at`. Callers of `push` pass `&FileKind::ALL`. Editor code that built `NO_ROOT` lines turns `Err(NoRoot)` into its refusal.

- [ ] **Step 4: Run the tests and the ignored shell tests**

Run: `cargo test -p osrs-sync` then `cargo test -p osrs-sync -- --ignored sh_` then `cargo test -p bankstander`
Expected: all PASS (the editor's existing no-root, copy and restore tests still pass through the refusal path).

- [ ] **Step 5: Commit**

```bash
git add crates/osrs-sync/src crates/bankstander/src/session.rs crates/bankstander/src/controller
git commit -m "Sync: the version rule is checked at the write; per-target game check; per-shell temp names; one no-root form"
```

---

### Task 2: Editor — version gating in one place, the save flow, clearer messages

**Findings:** S2-2, W-2, W-4, W-6, E8, U1, User-S1.

**Files:**
- Modify: `crates/bankstander/src/session.rs`, `controller/save.rs`, `controller/versions.rs`, `controller/ops.rs` (:216, :227), `controller/prompts.rs` (:609), `controller/poll.rs` (the restore-toast branch :384-388), `swaps_state.rs` (`unencodable_note`), `ui/accounts/mod.rs` (:68 "settings file")
- Test: `app_versions_tests.rs`, `app_retention_tests.rs`, `app_accounts_tests.rs`, `session.rs` tests, `swaps_state.rs` tests

**Interfaces:**
- Consumes: `VersionRule`, `SaveTarget::needs_game_closed`, `list_backups_strict`, `check_closed` (Task 1).
- Produces:
  - `Session::set_versions(&mut self, v: &osrs_sync::Versions)`, which replaces `set_accepted(&Accepted)`. `Controller::replace` calls it with `self.accepted.versions()`.
  - `Session::keep_history_from(&mut self, old: &Session)`: moves `undo`/`redo` over when the revisions match.
  - `VersionAsk { kind: FileKind, format: Format, version: String, account: String }`

**Rulings:**
- S2-2. **Ruling:** `Session` holds `osrs_sync::Versions`. `read_only(kind)` is `Some(v)` exactly when `versions.check(kind, original_bytes)` is `Err(Unusable { clean: true, version: v })`. `editable` and the `merge_with_disk`/`apply_edits` tests call `versions.check` and `same_version`. `Accepted` keeps only the load and save of `versions.txt` — cost: none.
- W-2. **Ruling:** for `Check::Save` with `w.session.source.needs_game_closed(&w.layout)`, the job calls `osrs_sync::check_closed(fs)` before `changed_on_disk`. A refusal returns the same `Job::Saved` with `Err(Refusal)` that `save_job` returns for `GameRunning`/`NoRoot`, with nothing merged — cost: none (the save ran this check anyway).
- W-4. **Ruling:** `Session::load` maps a swap file that `looks_damaged` flags ("it is empty", "its first line is not a version number") to `Locked(<that reason>)` instead of the formats crate's `unknown file version "…"`. An empty file is not treated as an empty version-1 file — why: unverified whether the client ever writes one, and editing it would write a file the client may not expect — cost: an empty file stays locked, with the right reason.
- W-6. **Ruling:** Backups… and the save toast's Restore use `list_backups_strict`. A failure is a failed run "Could not read the backups: …". "That backup is no longer kept" only shows when the listing succeeded without it. Account status and pruning stay lenient — cost: none.
- E8. **Ruling:** `check_disk_for` clones `Workspace { session: session.snapshot(), .. }`. `replace` and `replace_kinds` call `new.session.keep_history_from(&old)` for the same source, so undo works as before — cost: none.
- U1. **Ruling:** the dialog reads: "{file} in {account} is version {v}; Bankstander knows version {k}." / "It reads cleanly. A backup is made before every save." / "Continue: every account's {files} in version {v} can be edited, now and later." / "Not now: read only until you choose Edit anyway…". `{file}` is `kind.file_name()`, and `{files}` is the format's file names (`entryswaps.dat and entryswapsalt.dat`, `preferences2.dat`). `Format::name` returns those file names. Every "menu swap file"/"settings file" wording in the strip, toasts and cards uses the file name — cost: longer dialog text (wrapping is covered by the existing layout tests).
- User-S1. **Ruling:** `unencodable_note` says: "“→” can't be used: the game can't store this character (letters, digits and common punctuation only)." Bank and ground use the same function — cost: none.

- [ ] **Step 1: Write the failing tests**

```rust
fn session_and_sync_agree_on_what_is_editable()  // headers "1","01","2"(accepted),"2"(not),"3"(unclean) × kinds:
  // assert_eq!(s.read_only(k).is_none() && s.locked_reason(k).is_none(), versions.check(k, &bytes).is_ok())
fn keep_my_edits_after_a_version_change_is_refused() // app_versions_tests: conflict "can't be read to merge" open;
  // fs.put(game entryswaps.dat, clean v2); click "Keep my edits" → Results line contains "version 2", disk == v2 bytes
fn save_refuses_before_merging_while_the_game_runs() // game changed with edits, fs.set_running(true), Save
  // assert no conflict dialog, Results title "Save to …" failed with the game-running text, session.revision() unchanged
fn an_empty_swap_file_is_locked_as_empty()        // locked_reason(EntrySwaps) == Some("it is empty")
fn a_bom_swap_file_is_locked_as_not_a_version_number() // contains "its first line is not a version number", !contains('ï')
fn a_failed_backup_listing_is_reported_not_empty() // fail_reads_under(backups dir); Backups… → Results "Could not read the backups"
fn restore_toast_after_a_failed_listing_says_could_not_read() // !text.contains("no longer kept")
fn a_disk_check_keeps_undo()                      // edit, focus-return check reloads another kind → Undo still undoes the edit
fn version_question_says_what_each_answer_does()  // VersionAsk::lines(): contains "entryswaps.dat", the account label,
  // "every account's entryswaps.dat and entryswapsalt.dat in version 2", "read only until you choose Edit anyway"
fn unencodable_note_names_no_code_page()          // !contains("Windows-1252"); == the ruling text
```

- [ ] **Step 2: Run them and watch them fail** — `cargo test -p bankstander -- session_and_sync_agree keep_my_edits_after save_refuses_before an_empty_swap a_bom_swap a_failed_backup restore_toast_after a_disk_check_keeps version_question unencodable_note`. Expected: FAIL. A v1 model is written over v2, the dialog opens, the locked text is "unknown file version", the listing reads as empty, the old wording.

- [ ] **Step 3: Implement** the rulings above, at the signatures in Interfaces. `check_disk_for` and `resolve_conflict` both use the snapshot clone.

- [ ] **Step 4: Run** `cargo test -p bankstander`. Expected: all PASS, including the wording tests (update their expected strings to the U1 wording).

- [ ] **Step 5: Commit**

```bash
git add crates/bankstander/src/session.rs crates/bankstander/src/controller crates/bankstander/src/swaps_state.rs crates/bankstander/src/ui/accounts/mod.rs crates/bankstander/src/app_versions_tests.rs crates/bankstander/src/app_retention_tests.rs crates/bankstander/src/app_accounts_tests.rs crates/bankstander/src/app_wording_tests.rs
git commit -m "Versions: Session asks osrs-sync's rule; Save checks the game first; clearer locked, backup and version messages"
```

---

### Task 3: Settings out of the cache folder, one tolerant settings file, egui-free settings types

**Findings:** H1 (Important), S2-3, H2, S2-4, S2-6, S2-5, E4, H3.

**Files:**
- Create: `crates/bankstander/src/settings.rs` (egui-free: `DisplaySettings`, `LabelLength`, `FontChoice`, `DragHold`, the key=value reader, `dir_for`, `SettingsFile`, `Writer`)
- Modify: `herb_labels.rs` (keeps the table, `classify`, `label`, `install`/`current`/`paint`), `versions.rs` (`Accepted::load/save` take the settings dir, with migration), `app.rs` (`styled`, `apply`), `controller/mod.rs` (`fonts_dir` → `settings_dir` for versions; `Outcome.labels` → `Outcome.display`), `controller/versions.rs` (save path), `controller/toasts.rs` (gets `Toast`, `ToastKind`, `ToastAction`), `ui/session_bar.rs` (draws them; keeps `area()` as a free fn `toast_area(&Toast)`), `ui/theme.rs` (re-exports `FontChoice`; `RsFonts` moves to `fonts.rs`), `ui/widgets.rs` (`DragHold` leaves), `fonts.rs`, `ui/settings.rs` (imports), `drafts.rs` (`Draft::parse` unknown keys), `crates/osrs-fonts/src/{lib,fetch}.rs` (Quill 8 removed), `lib.rs` (module).
- Test: `settings.rs` tests (moved from `herb_labels.rs`), `drafts.rs` tests, `app_ui_tests.rs`, `osrs-fonts` tests.

**Interfaces:**
- Produces:
  - `pub(crate) struct DisplaySettings { seeds, herbs, grimy, plants: bool, length: LabelLength, bank_drag_hold, swaps_drag_hold: DragHold, ui_scale: Option<u16>, font: FontChoice }` (Copy). This is the renamed `LabelSettings`, every use renamed.
  - `pub(crate) fn dir_for(cache_dir: &Path) -> PathBuf`, with `dir_on(cache_dir, android)`: Android `<app>/no_backup/settings`; desktop `cache_dir.with_file_name("settings")` (`%LOCALAPPDATA%\bankstander\settings`); a cache dir not named `cache` → `cache_dir.join("settings")`.
  - `pub(crate) struct SettingsFile { pub display: DisplaySettings, other: Vec<String> }`, with `load(dir: &Path, old_dir: &Path) -> SettingsFile`, `save(&self, dir: &Path) -> io::Result<()>` and `with(&self, d: DisplaySettings) -> SettingsFile`.
  - `pub(crate) struct Writer`, with `Writer::spawn(dir: PathBuf) -> Writer`, `fn save(&self, f: SettingsFile)` (latest wins, one background thread) and `fn flush(&self)` (blocks until written; on exit and in tests).
  - `Accepted::load(dir: &Path, old_dir: &Path) -> Accepted`, `Accepted::save(&self, dir: &Path)`.
  - `fonts::RsFonts` (the struct, moved from `ui::theme`, without a `quill8` field).

**Rulings:**
- H1/S2-3. **Ruling:** `display.txt` and `versions.txt` live in `settings::dir_for(cache_dir)`. Migration: when the new file is missing and `<cache>/fonts/<name>` exists, it is read and written to the new place (`write_atomic`). The old file is left — why: older builds from other worktrees still read it, and the new location wins once it exists — cost: a stale old copy stays in the cache.
- H2/S2-4/S2-6. **Ruling:** one tolerant reader. Each `key=value` line sets its key. A bad value leaves that key at its default, and the other keys are kept. Missing keys are defaults. Unknown keys and unreadable lines go to `SettingsFile.other` and are written back after the known keys. `versions.txt` keeps its own (already tolerant) reader.
- S2-4 (drafts part). **Ruling:** `Draft::parse` skips an unknown `key value` line. An unknown key whose value is `bytes <n>` skips `n` bytes too. The magic stays `bankstander draft 2` (bump it only for incompatible changes). The convention is documented at `MAGIC` — why: drafts carry byte payloads, so skipping must know their length — cost: already shipped older builds still refuse v2 drafts (can't be fixed from here).
- S2-5. **Ruling:** `Toast`/`ToastKind`/`ToastAction` move to `controller/toasts.rs`. `RsFonts` moves to `fonts.rs`. `FontChoice` and `DragHold` move to `settings.rs`. `controller/` and `fonts.rs`/`herb_labels.rs`'s settings part then import nothing from `ui` — cost: none.
- E4. **Ruling:** `App::apply` hands the file to `Writer::save` (background thread, latest wins), never `write_atomic` on the UI thread. `App` drops `Writer` on exit, which flushes — cost: a crash within ms of a change can lose that one change.
- H3. **Ruling:** remove Quill 8 completely: `Face::Quill8`, its fetch groups, `RsFonts.quill8`, its place in `fonts::outdated`, and the test fills. An existing `RuneScape-Quill-8.ttf` on disk is left (never read) — cost: a few KB stay in old caches.

- [ ] **Step 1: Write the failing tests**

```rust
fn settings_live_beside_drafts_not_in_the_cache() // dir_on("/data/user/0/app/cache", true) == "/data/user/0/app/no_backup/settings";
  // dir_on("C:/x/bankstander/cache", false) == "C:/x/bankstander/settings"; dir_on("/tmp/t", false) == "/tmp/t/settings"
fn settings_move_out_of_the_cache_folder_once()  // old fonts/display.txt "font=noto_sans\nui_scale=150\n" + versions.txt "swaps=2"
  // load → display.font == NotoSans, ui_scale == Some(150), accepted.contains(Swaps,"2"); new files exist; old files still exist;
  // then delete the cache dir → load again gives the same values
fn display_settings_keep_unknown_lines_and_other_keys() // "font=noto_sans\nui_scale=175\ntheme=dark\nbank_drag_hold=600\n"
  // display.font == NotoSans, ui_scale == None, bank_drag_hold.ms() == 600; save → file contains "theme=dark"
fn a_bad_value_resets_only_its_key()             // "seeds=maybe\nherbs=false\n" → seeds == true (default), herbs == false
fn a_draft_with_an_unknown_line_still_reads()     // insert "future 1\n" after the header → Draft::parse Ok, same files
fn an_unknown_line_with_bytes_is_skipped()        // "blob bytes 3\nxyz" before "file …" → Ok, files intact
fn settings_writes_leave_the_ui_thread_and_last_wins() // Writer: save(a); save(b); save(c); flush() → file == render(c)
fn quill8_is_no_longer_built()                    // Face::ALL.len() == 3; fonts::outdated ignores a lone old Quill-8 file
fn controller_builds_without_ui()                 // compile-time: controller/toasts.rs has no `use crate::ui`
  // (pin it with a test that greps include_str!("controller/mod.rs") etc. for "crate::ui::" → none)
```
Update `ui_scale_is_saved_once_picked` (`ui_scale=137` → that key `None`, others kept) and `settings_roundtrip_and_corrupt_is_default` (per-key).

- [ ] **Step 2: Run and watch them fail** — `cargo test -p bankstander -- settings_ display_settings a_bad_value a_draft_with an_unknown_line quill8 controller_builds` and `cargo test -p osrs-fonts`. Expected: FAIL to compile (new module), then on assertions (unknown line → defaults, Quill 8 present).

- [ ] **Step 3: Implement** in the order: `settings.rs` (types moved, reader, `dir_for`, migration, `Writer`) → herb_labels/theme/widgets/fonts re-pointed → toasts move → controller `settings_dir` → `app.rs` wiring → drafts reader → Quill 8 removal (also the module doc "The three RuneScape interface fonts" in `osrs-fonts/src/lib.rs`).

- [ ] **Step 4: Run** `bash scripts/check.sh`. Expected: green.

- [ ] **Step 5: Commit** (two commits: settings and toasts; then Quill 8)

```bash
git add crates/bankstander/src/settings.rs crates/bankstander/src/herb_labels.rs crates/bankstander/src/versions.rs crates/bankstander/src/app.rs crates/bankstander/src/lib.rs crates/bankstander/src/fonts.rs crates/bankstander/src/drafts.rs crates/bankstander/src/controller crates/bankstander/src/ui
git commit -m "Settings: kept beside the drafts, not in the cache; one tolerant file; written off the UI thread"
git add crates/osrs-fonts/src crates/bankstander/src
git commit -m "Fonts: Quill 8 is no longer built"
```

---

### Task 4: Drafts and logging — failures shown, nothing typed or named in the logs, a log on the phone

**Findings:** W-7, P1, P2, V-6, V-7, Safe-S1, Safe-S2.

**Files:**
- Modify: `drafts.rs` (`Keeper::flush`), `background.rs`, `controller/jobs.rs` (`spawn_job`, finished-job log), `controller/report.rs`, `controller/poll.rs` (`replace` note), `android.rs` (`flush_draft`, `copy_text`), `app.rs` (`catch_unwind` sites :318, :360, :376; the draft toast), `icons.rs` (:181), `file_log.rs`, `lib.rs` (Android logger), `ui/settings.rs` ("Copy log"), `java/dev/bankstander/app/AndroidUi.java` (`copyText`), `crates/osrs-js5/src/{openrs2,reftable,lib}.rs`, `crates/osrs-js5/Cargo.toml` (crc32fast = "1", already in the lock), the osrs-fonts/osrs-menus callers of `group`.
- Test: `drafts.rs`, `background.rs`, `file_log.rs`, `app_drafts_tests.rs`, `app_ui_tests.rs`, `native_bus.rs`-style log tests, `osrs-js5` tests.

**Interfaces:**
- Consumes: `osrs_sync::log_safe` (Task 1).
- Produces:
  - `background::panic_for_log(message: &str, debug: bool) -> String`: release `"stopped with an error (panic)"`, debug `"stopped with an error: {message}"`.
  - `Keeper::take_failure(&self) -> Option<Option<String>>`: `Some(Some(why))` once after the first failed write of a run of failures, `Some(None)` once after the next success, else `None`.
  - `controller::report::run_log_line(run: &Run) -> String`
  - `android::copy_text(text: &str) -> Result<(), String>`
  - `GroupInfo { id, name_hash, crc: u32, files }`, `OpenRs2::group(&self, cache_id: u32, archive: u32, g: &GroupInfo) -> Result<Vec<u8>, Js5Error>`, `Js5Error::Crc { group: u32 }`, and `fn read_capped(r: impl Read, cap: u64) -> Result<Vec<u8>, String>`.

**Rulings:**
- W-7. **Ruling:** one Failed toast "Unsaved edits can't be kept as a draft: {why}" after the first failed periodic write. It is removed (by its id) on the next success. Unencodable text stays silent: the save refusal says why — cost: none.
- P1. **Ruling:** every `catch_unwind` site logs `panic_for_log(m, cfg!(debug_assertions))`. `spawn_job` uses `fail_private(shown = "Stopped with an error: {m}", logged = panic_for_log(..))`, so Results still shows the message — cost: none.
- P2. **Ruling:** `replace` returns the label text for Results and a key-free text for the log ("the open account: its files could not be read again, so what is open is kept ({why})"). Both log sites use the key-free text (`fail_private`) — cost: none.
- V-6. **Ruling:** one Info line per finished job: `run_log_line` = "{title}: wrote {kind} of {u0-…6789}, …; backups {names}" from the report's `Copied`/`Backup` subjects, through `log_safe`, never text. `log.txt` stamps are `%Y-%m-%d %H:%M:%S%:z` — cost: one log line per job.
- V-7. **Ruling:** Android also writes `log.txt` (the same `FileLog`, 1 MB rotation) into `<app>/cache/` next to logcat. Settings › Results gets "Copy log": the desktop uses `ctx.copy_text`, Android `AndroidUi.copyText` (ClipboardManager), with the last 200 lines. No share intent — why: the clipboard reaches any messenger without a FileProvider — cost: a new JNI method (checked on the device, Task 6 checklist). This adds one row to the phone's Settings: required by the finding.
- Safe-S1. **Ruling:** do both optional fixes. The reference table keeps each group's CRC, and `group()` compares `crc32fast::hash(container bytes without the 2-byte version trailer)` before decoding. `get` reads `MAX_BODY + 1` and fails "larger than 64 MiB". The reference table itself stays trusted on TLS — cost: one hash per download.
- Safe-S2. **Ruling:** no code change. The upstream glyph-source check goes on the todo list as "before any public release" (Task 8 writes it) — why: personal use, and the file ships as egui does upstream — cost: none.

- [ ] **Step 1: Write the failing tests**

```rust
fn a_draft_that_cannot_be_written_shows_one_toast() // drafts dir replaced by a file; run 30 s of frames → exactly one
  // Failed toast containing "can't be kept as a draft"; 60 s more → still one; restore the dir → after the next write, none
fn panics_are_logged_without_their_message_in_release() // panic_for_log("tag 'Zé'", false) == "stopped with an error (panic)"
fn a_job_panic_shows_its_message_but_logs_none()   // spawn_job panicking "secret tag" → Results line contains "secret tag";
  // test_log lines contain none
fn a_failed_reread_logs_no_account_name()          // reopen with every read failing → test_log lines !contains("Test Main")
fn a_finished_save_logs_what_it_wrote()            // test_log has a line with "wrote entryswaps.dat" and "u0-…" and a backup name
fn log_lines_carry_the_utc_offset()                // FileLog line matches r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d[+-]\d\d:\d\d "
fn copy_log_copies_the_last_lines()                // kittest: click "Copy log" → ctx output copied_text ends with the newest line
fn a_group_with_the_wrong_crc_is_refused()         // osrs-js5: testutil container, check_crc(bytes, crc^1, 7) → Err(Js5Error::Crc{group:7})
fn a_body_over_the_cap_is_refused()                // read_capped(&[0u8; 11][..], 10) → Err containing "larger"
```

- [ ] **Step 2: Run and watch them fail** — `cargo test -p bankstander -- a_draft_that_cannot panics_are_logged a_job_panic a_failed_reread a_finished_save log_lines_carry copy_log` and `cargo test -p osrs-js5`. Expected: FAIL (no toast, message in the log, the name in the log, no offset, no button, no CRC check).

- [ ] **Step 3: Implement** the rulings. `cargo apk check -p bankstander-android` (env from Task 5's `scripts/android-env.sh` if it exists yet, else the README exports) compiles the Android-only `copy_text` and logger code.

- [ ] **Step 4: Run** `bash scripts/check.sh`. Expected: green.

- [ ] **Step 5: Commit**

```bash
git add crates/bankstander/src crates/bankstander/java/dev/bankstander/app/AndroidUi.java crates/osrs-js5 crates/osrs-fonts/src crates/osrs-menus/src Cargo.lock
git commit -m "Logs: no panic text or account names; one line per job; a log and Copy log on the phone; draft failures shown; OpenRS2 CRCs"
```

---

### Task 5: Android build (16 KB pages, smaller APK), a check gate that runs and says what it skipped

**Findings:** V-1 (Important), V-2 (Important), V-9, V-10, E1, E2, User-S3, User-S4.

**Files:**
- Create: `.cargo/config.toml`, `scripts/android-env.sh`, `scripts/build-apk.sh`, `scripts/hooks/pre-commit`, `scripts/subset-fonts.sh`, `crates/bankstander/tests/glyph_coverage.rs`
- Modify: `scripts/check.sh`, `scripts/install-hooks.sh`, `Cargo.toml` (`strip`, version), `crates/bankstander/assets/fonts/*.ttf` (subset; the full files move by `git mv` to `crates/bankstander/assets/fonts/full/`)

**Interfaces:**
- Produces: `scripts/android-env.sh` (sourced; every value overridable). `ANDROID_HOME=$LOCALAPPDATA/Android/Sdk`, `ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/26.3.11579264`, `JAVA_HOME=$LOCALAPPDATA/Programs/jdk-17.0.21.1+2`, `ANDROID_USER_HOME=$LOCALAPPDATA/Android/user-home`, `unset ANDROID_SDK_HOME`, the keystore variables when the files exist. It sets nothing when the NDK folder is missing and returns 1. `scripts/build-apk.sh` sources it, runs `cargo apk build -p bankstander-android --release` with `RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"`, then checks alignment.

**Rulings:**
- V-1. **Ruling:** the hook is tracked as `scripts/hooks/pre-commit`. `install-hooks.sh` sets `git config core.hooksPath scripts/hooks` (relative, so each worktree uses its own copy) and is run once in this task. `check.sh` sources `android-env.sh` when `ANDROID_NDK_ROOT` is unset and the default NDK exists. It ends "All checks passed." only with no skips, else "Checks passed (skipped: cargo deny, cargo apk check)". `--strict` (the hook passes it) turns a skip into exit 1 — why: the gate must not look green while blind — cost: every commit runs the full gate (minutes); `--no-verify` only with the user's say-so.
- V-2. **Ruling:** both `.cargo/config.toml` (`[target.aarch64-linux-android] rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]`, for plain cargo builds) and `RUSTFLAGS` in `build-apk.sh`. cargo-apk builds its own `CARGO_ENCODED_RUSTFLAGS` from `RUSTFLAGS` and ignores config rustflags. `build-apk.sh` fails unless every `LOAD` line of `llvm-readelf -lW` shows `0x4000` or more. Zip alignment isn't checked: the `.so` is stored deflated, so it is extracted at install — cost: none. NDK r28 not adopted (a toolchain move for no gain beyond this flag).
- V-9. **Ruling:** version `0.1.0` → `0.1.1` now. `build-apk.sh` prints the version, and README (Task 8) says to bump the patch version for each APK put on the phone, to back up `%LOCALAPPDATA%\bankstander\signing`, and `adb install -r -d` for a downgrade — cost: none.
- V-10. **Ruling:** `check.sh` runs `cargo test -p osrs-sync -- --ignored sh_` when `git diff --cached --name-only` lists `rootfs.rs` or `rootshell.rs`, or with `--full` — cost: about 3 minutes on those commits.
- E1. **Ruling:** `strip = "symbols"`. No unstripped copy is kept — cost: tombstones are unsymbolized (the panic hook logs locations, which don't need symbols).
- E2. **Ruling:** subset with fontTools (`py -m pip install --user fonttools`, a one-off for the executor). `scripts/subset-fonts.sh` reads `assets/fonts/full/*.ttf` (moved with `git mv`, so no new bytes in history). Noto Sans keeps U+0020–007E, U+00A0–00FF, the CP-1252 0x80–0x9F code points, U+2000–206F and U+2190–21FF, plus the symbols the sources use. The emoji fonts keep only the code points the sources use. `include_bytes!` paths stay the same — cost: a new symbol in the UI needs a re-run, and `glyph_coverage` fails until then.
- User-S3. **Ruling:** no code change: adding a private remote is the owner's call (an account and a host). Task 8 puts it on the todo list — cost: none.
- User-S4. **Ruling:** `android-env.sh` and `build-apk.sh` as above. The README's per-shell exports become `source scripts/android-env.sh` (Task 8) — cost: none.

- [ ] **Step 1: RED, seen on this machine**
  - Run: `"$LOCALAPPDATA/Android/Sdk/ndk/26.3.11579264/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-readelf.exe" -lW target/aarch64-linux-android/release/libbankstander_android.so | grep LOAD`. Expected: `0x1000` alignment (the bug).
  - Run: `PATH="$(echo "$PATH" | tr ':' '\n' | grep -v cargo-deny | paste -sd:)" bash scripts/check.sh` with cargo-deny hidden (or `CARGO_DENY=false`). Expected: today it prints "All checks passed." while skipping (the bug).
  - Write `tests/glyph_coverage.rs`: `every_symbol_the_ui_uses_has_a_bundled_glyph`. For each char > U+007F in `src/**/*.rs` and each CP-1252 printable char, assert `skrifa::FontRef::new(bytes).charmap().map(c).is_some()` for at least one of the three bundled fonts. Run it on the full fonts: PASS (it pins the subset next).
- [ ] **Step 2: Implement** the files above. Subset the fonts with the script. Run `glyph_coverage` again: PASS. Run `cargo test -p bankstander fonts` (the skrifa checks and the "labels fit" tests): PASS.
- [ ] **Step 3: GREEN**
  - Run: `bash scripts/build-apk.sh`. Expected: APK built, "LOAD alignment 0x4000 OK", version 0.1.1. Compare its size with the 7.64 MB baseline: expect about 1.2 MB smaller.
  - Run: `bash scripts/check.sh` in a plain Git Bash (no exports). Expected: `cargo apk check` runs, and the summary has no skips.
  - With cargo-deny hidden: "Checks passed (skipped: cargo deny)", exit 0. With `--strict`: exit 1.
  - Run: `bash scripts/install-hooks.sh && git config core.hooksPath`. Expected: `scripts/hooks`.
- [ ] **Step 4: Commit**

```bash
git add .cargo/config.toml scripts Cargo.toml Cargo.lock crates/bankstander/assets/fonts crates/bankstander/tests/glyph_coverage.rs
git commit -m "Android: 16 KB page alignment, symbols stripped, subset fonts; check.sh says what it skipped; tracked hook"
```

---

### Task 6: Tests, flakes, shot folders and the device checklist

**Findings:** V-3 (Important), V-4, V-5, V-11, V-12, H14, U10.

**Files:**
- Create: `docs/device-checklist.md`
- Modify: `crates/osrs-sync/src/rootfs.rs` (tests module only: `test_shells()`, `dump_root_scripts`, toybox-output cases), `crates/bankstander/src/app_drafts_tests.rs`, `app_layout_tests.rs`, `test_support.rs` (`review_png_dir`), `app_ui_tests.rs`/`app_adaptive_tests.rs`/`app_versions_tests.rs`/`app_layout_tests.rs` (shot paths), `drafts.rs` (one `#[cfg(test)]` hook), `app.rs` (the V-12 comment on `ui_scale` only), `.gitignore`

**Interfaces:**
- Produces:
  - `test_support::review_png_dir(group: &str) -> PathBuf`: `.superpowers/shots/<group>`, created.
  - `Keeper::writes_started_for_test(&self) -> usize`
  - In `rootfs.rs` tests, `fn test_shells() -> Vec<String>`: `OSRS_TEST_SHELLS` (space-separated) or `sh dash`, keeping those that run `-c true`. Every `sh_` test loops over it.

**Rulings:**
- V-3. **Ruling:** what can be tested here is tested here. This PC has no busybox, toybox or mksh (`command -v` finds only `sh` and `dash`), so nothing is claimed about them:
  1. The `sh_` tests run under every shell `test_shells()` finds.
  2. New non-ignored parser tests feed toybox-style output (`stat %F` "regular file" for an empty file, toybox's missing-file text) to `parse_entries`/`stat_many`'s reader.
  3. An ignored `dump_root_scripts` writes every script the app sends (write, probe, stat_many, listing, missing check, remove, mkdir, pidof/force-stop) into `target/root-scripts/*.sh`, for `sh -n` on the phone.
  4. `docs/device-checklist.md` lists the device checks, and the README's Known limits gets a line for the recorded outcome (Task 8).
  Cost: the device paths stay unverified until the user runs the checklist.
- V-4. **Ruling:** the test advances frames only until the keeper has started its write (`writes_started_for_test() == 1`, at most 301 steps). It then waits in real time with the frame clock held (as `wait_idle_still` does), asserts unchanged after `run_steps(200)` (20 s of frame time from the first write), then waits for the newer draft — cost: none.
- V-5. **Ruling:** `removed_scene` waits with `wait_idle_still` after Remove. Every other layout scene that waits on a job and then reads a toast switches too (grep `wait_idle(h);` followed by a toast check) — cost: none.
- V-11. **Ruling:** no code change: the shots show game art and can't be committed, and the geometry checks cover layout. The checklist gets a "look at the PNGs" step — cost: colour and glyph regressions stay a human check.
- V-12. **Ruling:** comment and checklist only. The doc comment on `App::ui_scale` names egui-winit 0.35's `monitor_size` convention (points at the current zoom), with the function it relies on. The desktop part of the checklist gets: a 2560 px monitor at 100 % and 125 %, dragging across 2200 pt, maximize and restore, and moving to a second monitor — cost: none.
- H14. **Ruling:** every shot test writes to `review_png_dir("<area>")` under `.superpowers/shots/`, created if missing. One README line (Task 8): `cargo test -p bankstander -- --ignored screenshots shots` — cost: old shot folders stay where they are (git-ignored).
- U10. **Ruling:** the tracked root `.gitignore` gets `.superpowers/` — cost: none.

- [ ] **Step 1: Write the failing or new tests**

```rust
fn toybox_stat_output_reads_as_files()            // parse_entries(b"a/\n/\nregular file|0\n") → File size 0 (toybox says no "empty")
fn toybox_missing_text_is_missing()               // stat_many reader: "stat: '/x': No such file or directory" → Missing
fn review_png_dir_is_created_under_shots()        // review_png_dir("t") ends with ".superpowers/shots/t" and exists
fn shot_folder_is_git_ignored()                   // `git check-ignore -q .superpowers/shots/x.png` exits 0 (skip if git missing)
```
Rewrite `unsaved_edits_are_drafted_at_most_every_30_s` per V-4, and `removed_scene` per V-5.

- [ ] **Step 2: Run and watch them fail** — `cargo test -p osrs-sync toybox` and `cargo test -p bankstander -- review_png_dir shot_folder`. Expected: FAIL (helper missing; `.gitignore` lacks `.superpowers/`). The toybox cases may already pass: if so, they stay as regression pins, and the RED evidence is the old flake mechanism (next step).
- [ ] **Step 3: Implement**, then check the flakes under load. Run `for i in $(seq 20); do cargo test -p bankstander -- unsaved_edits_are_drafted removed_scene -q || break; done`, three runs in parallel shells while `cargo test --workspace` runs. Expected: 60/60 pass. Record the count in the commit message.
- [ ] **Step 4: Write `docs/device-checklist.md`.** Header: device, Android version, root manager and version, date, APK `BUILD_LABEL`. Each item says what to do, the expected result and a result box:
  1. The APK from `scripts/build-apk.sh` installs and starts on a 16 KB-page device or with the developer option "16 KB page size", and on the user's phone.
  2. `adb push target/root-scripts /data/local/tmp/osrs-scripts` and `adb shell 'for f in /data/local/tmp/osrs-scripts/*.sh; do sh -n "$f" || echo BAD "$f"; done'` print nothing (mksh syntax).
  3. `adb shell su -c 'touch /data/local/tmp/e; stat -c %F /data/local/tmp/e; stat -c %F /data/local/tmp/none'` shows "regular file" or "regular empty file", and "No such file or directory" (English).
  4. Logcat shows "root writes flush with …" once per app run.
  5. Drafts: edit, press Home, `adb shell am kill dev.bankstander.app`, reopen: the draft is offered.
  6. Timeout: with the root manager's prompt left unanswered, the job ends with the timeout text.
  7. The Accounts listing shows both profiles under mksh/toybox.
  8. Keep my edits after playing: edit, play, quit, Save: merged toast, file correct.
  9. Save, Copy settings (with the per-file ticks) and Restore on the root listing; Results and backups as expected.
  10. Settings › Copy log pastes into another app.
  11. Interface size 125 % on the phone (Task 7) leaves no clipped controls.
  12. The desktop monitor checks (V-12).
  13. Look at the review PNGs (V-11).
  End with "Record the outcome in README › Known limits (device, Android, root manager, date)."
- [ ] **Step 5: Run** `bash scripts/check.sh` (green) and `cargo test -p osrs-sync -- --ignored sh_ dump_root_scripts` (PASS; scripts in `target/root-scripts/`).
- [ ] **Step 6: Commit**

```bash
git add .gitignore docs/device-checklist.md crates/osrs-sync/src/rootfs.rs crates/bankstander/src/test_support.rs crates/bankstander/src/drafts.rs crates/bankstander/src/app.rs crates/bankstander/src/app_drafts_tests.rs crates/bankstander/src/app_layout_tests.rs crates/bankstander/src/app_ui_tests.rs crates/bankstander/src/app_adaptive_tests.rs crates/bankstander/src/app_versions_tests.rs
git commit -m "Tests: frame clock held across job waits (two flakes); shots in one ignored folder; root scripts under every shell found; device checklist"
```

---

### Task 7: UI, UX and accessibility

**Findings:** U2, U3, U4, U5, U6, U7, U8, U11, U12, U13, User-S2, User-S5, E5, E6, E10, S2-13, H12.

**Files:**
- Modify: `ui/settings.rs` (Display rows), `ui/layout.rs` (`ANDROID_UI_SCALES`), `app.rs` (Android zoom, the build offer), `ui/widgets.rs` (menu key, `option_row` focus ring), `ui/swaps.rs` (option menu entries, row name, `line_key`), `ui/bank/mod.rs` (tag menu, constants), `ui/bank/grid.rs` (focus rings), `ui/ground.rs`, `ui/picker.rs`, `ui/accounts/mod.rs` (`last_saved`), `ui/accounts/dialogs.rs` (Copy ticks), `controller/ops.rs`/`controller/jobs.rs` (`SyncOp.kinds` into `push`), `herb_labels.rs` (`paint_text`), `ui/theme.rs` (`slot_label_sizes` memo, `fonts_revision`), `add_dialog.rs`, `settings.rs` (`build_offered` key), `controller/toasts.rs` (`ToastAction::BuildGameData`)
- Test: `app_layout_tests.rs`, `app_swaps_tests.rs`, `app_bank_tests.rs`, `app_add_tests.rs`, `app_accounts_tests.rs`, `app_ui_tests.rs`, `widgets.rs` tests, `herb_labels.rs` tests

**Interfaces:**
- Consumes: `push(.., kinds, ..)` (Task 1), `SettingsFile`/`DisplaySettings` (Task 3), `controller/toasts.rs` types (Task 3).
- Produces:
  - `layout::ANDROID_UI_SCALES: [u16; 2] = [100, 125]`
  - `SyncOp` copy variants gain `kinds: Vec<FileKind>`
  - `DisplaySettings.build_offered: bool` (key `build_offered`)
  - `theme::fonts_revision(ctx: &egui::Context) -> u64` (bumped by `install_rs`)
  - `widgets::menu_key(resp: &Response) -> bool` (Shift+F10 or the context-menu key while `resp.has_focus()`)

**Rulings:**
- U2. **Ruling:** Interface size on Android too, with 100 % and 125 % (`ANDROID_UI_SCALES`), default 100 % (no auto), applied with `ctx.set_zoom_factor`. `Configuration.fontScale` isn't read — why: a 150/200 % step leaves under 330 pt on a 412 dp phone, and following fontScale would change the default phone layout — cost: the phone gets one Settings row; the system font size still has no effect.
- U3. **Ruling:** `choose_option` also opens on `menu_key`. The option row's menu gets "Move up", "Move down" and "Make left-click". The tag menu gets "Move tag up" and "Move tag down". Grid arrow keys are not added — why: the menus cover reordering, and arrows already scroll — cost: keyboard grid placement still needs the mouse.
- U4. **Ruling:** `focus_ring` at every site the review lists. The existing focus-ring test becomes a sweep — cost: none.
- U5. **Ruling:** accessible name "{name}, {context}: {left-click} first, then {n} more" (or "{name}, {context}: {left-click}" when n = 0), and `WidgetInfo::selected` carries the selection — cost: none.
- U6. **Ruling:** no default changes (the defaults were set two commits ago on purpose). When the RuneScape font is in use and the effective ppp (`native × zoom`) gives no crisp size, Settings › Font shows: "RuneScape text is crisp at 100 % and 200 %; Noto Sans is sharper at this size." — cost: soft text stays the default at 125 %, now with a pointer to the sharper choice.
- U7. **Ruling:** the titles read "Bank: hold before dragging (ms, touch screens)" on non-Android builds, still shown (a touch laptop needs them). Android is unchanged — cost: none.
- U8. **Ruling:** a "Label length" title, and `segmented_named(.., |l| format!("Label length {l}"))` — cost: one row on the phone's Settings (the finding requires it).
- U11. **Ruling:** at start, when no RuneScape font is built and `!build_offered`, one Info toast: "Build the RuneScape fonts and game menus from the game cache (about 3 MB download)?" with [Build] [Not now]. Either answer sets `build_offered`. Build runs Refresh fonts, then Refresh menus — cost: one toast on first start.
- U12. **Ruling:** `%-d %b %Y` when the year differs from now's — cost: none.
- U13. **Ruling:** no code change (a recorded ruling: the game's 8-column bank, and the hit areas are as large as the layout allows) — cost: none.
- User-S2. **Ruling:** no code change: AccessKit is desktop-only in eframe, and the README already says so — cost: none.
- User-S5. **Ruling:** the Copy dialog gets three ticks (Swaps / Shift-click swaps / Bank tags, ground items and client settings), all on by default. At least one must be on for Copy to be enabled. The choice goes through `SyncOp.kinds` to `push`. The conflict check (`copy_conflicts`) only looks at the ticked kinds — cost: three rows in the phone's Copy dialog (the finding requires them).
- E5. **Ruling:** a shrunk size rounds down to 0.5 px at the native ppp (`(s * ppp * 2.0).floor() / (ppp * 2.0)`). `slot_label_sizes` is memoised in `ctx.data` by `(ppp bits, FontChoice, fonts_revision)`. No per-text memo: egui caches galleys — cost: none.
- E6. **Ruling:** `line_key` hashes `fonts_revision(ctx)` and the `FontChoice` — cost: none.
- E10/S2-13. **Ruling:** the add dialog's rows draw through `Icons::texture(id)`. `Sprites` and `BankView::find_sprites` go. The Android native dialog keeps receiving file paths, which it reads in Java — cost: none.
- H12. **Ruling:** name the inline numbers with their current values: `BANK_SIDE_W = 340.0`, `SIDE_SHARE = 0.45`, `SIDE_MIN_H = 200.0`, `ABOVE_KEYBOARD_MIN = 100.0`, `GROUND_COLUMN_W = 360.0`, `TOOLTIP_MAX_W = 360.0`, `TOOLTIP_PAD = 16.0`. A comment says why the bank side panel (340) is narrower than the inspector (360–480): it sits beside an 8-column grid. No layout change — cost: none.

- [ ] **Step 1: Write the failing tests (kittest)**

```rust
fn android_interface_size_at_125_fits_a_phone()   // 412×915, zoom 1.25, every screen: overflows(..) empty, buttons_on_screen ok
fn settings_offer_interface_size_steps_for_the_platform() // settings with ANDROID_UI_SCALES → labels "Interface size 100%", "…125%" only
fn shift_f10_opens_the_focused_items_menu()       // focus a bank item, Shift+F10 → menu with "Remove" visible
fn option_menu_moves_an_option_up()               // option 2's menu "Move up" → order swapped, one undo step
fn option_menu_makes_an_option_left_click()       // "Make left-click" → it is first
fn tag_menu_moves_a_tag_down()                    // "Move tag down" → tag order changed
fn every_focusable_widget_draws_a_focus_ring()    // Tab through bank (tags, New tag, items), ground rows, picker rows, option row icons:
  // for each focused id, the painted shapes include the focus-ring stroke
fn swap_row_is_announced_with_its_options()       // get_by_label("Battlestaff, Bank · Withdraw: Withdraw-1 first, then 3 more"), selected flag
fn font_hint_shows_when_runescape_is_soft()       // ppp 1.25, RuneScape built → label contains "Noto Sans is sharper"; ppp 1.0 → absent
fn hold_settings_say_touch_screens_on_desktop()   // label "Bank: hold before dragging (ms, touch screens)"
fn label_length_is_named()                        // get_by_label("Label length Short")
fn first_start_offers_to_build_fonts_once()       // fresh settings dir → one toast with "Build"; restart → none
fn last_saved_shows_the_year_when_not_this_year() // at 2025-12-12, now 2026-12-17, +01:00 → "Last saved 12 Dec 2025 · backed up"
fn copy_can_leave_out_bank_tags()                 // untick "Bank tags, ground items and client settings" → target's preferences2.dat unchanged, entryswaps.dat copied
fn shrunk_label_sizes_are_half_pixel_steps()      // a label that doesn't fit at the smallest size → (size * ppp * 2.0).fract() == 0.0
fn label_sizes_follow_a_font_switch()             // switch font → slot_label_sizes recomputed (sizes differ)
fn swap_card_heights_are_measured_again_after_a_font_switch() // 300 lines, switch font, scroll to end → content height == sum of measured rows
fn add_dialog_rows_draw_shared_icons()            // Icons preloaded with id 4151 → the row paints an Image shape; no Sprites type remains
```

- [ ] **Step 2: Run and watch them fail** — `cargo test -p bankstander -- android_interface settings_offer shift_f10 option_menu tag_menu every_focusable swap_row_is font_hint hold_settings label_length first_start last_saved copy_can_leave shrunk_label label_sizes_follow swap_card_heights add_dialog_rows`. Expected: FAIL on the missing labels, menus, rings and offer, and on the stale heights.
- [ ] **Step 3: Implement** the rulings. Phone layouts change only in Settings (Interface size row, Label length title, Copy log from Task 4) and the Copy dialog ticks. All other layout tests must pass unchanged.
- [ ] **Step 4: Run** `bash scripts/check.sh` (green, including `cargo apk check`).
- [ ] **Step 5: Commit** (one commit per group: a11y; Settings/Android size; Copy ticks; label/height/icon efficiency)

```bash
git add crates/bankstander/src
git commit -m "A11y: menu key, reorder by menu, focus rings, named swap rows"
```
(and likewise for the other three groups, each with its own explicit paths)

---

### Task 8: Docs, todo, specs, and structure-only refactors

**Findings:** H4, U9, H5, Safe-open-trust, H6, S2-11, H7, H8, S2-12, H9, H10, H11, H13, S2-10, E9.

**Files:**
- Modify: `README.md`, `docs/todo.md`, `docs/superpowers/specs/2026-12-02-bankstander-design.md` (:39), `docs/superpowers/specs/2026-12-02-bankstander-theme-design.md` (:16, :72-77), `sync-folder.md`
- Split: `crates/bankstander/src/ui/widgets.rs` → `ui/widgets/{mod,touch,chip,button,dialog,menu,drag,nav,slot}.rs` (+ `tests.rs`)
- Modify: `app.rs` (structs, `layout` split), `ui/swaps.rs`, `ui/bank/mod.rs`, `ui/ground.rs`, `swaps_state.rs`, `bank_state.rs`, new `ground_state.rs`, `session.rs` (test imports), `crates/osrs-items/src/lib.rs` (`ItemsError`), the editor's `fetch_all` caller

**Interfaces:**
- Produces: `osrs_items::ItemsError { Network(String), Format(String), Truncated(usize) }` (Display), with `fetch_all() -> Result<Vec<Item>, ItemsError>`. App structs: `Display { fonts, fonts_ppp, zoom_set, auto_scale, auto_seen, fonts_rx, fonts_fetch, display }` with `ui_scale`, `apply_zoom` and `zoom_keys` as methods; `MenusState` (the 7 `menus*` fields); `ItemsState { db, rx, error }`. Moves: `swaps_state::{Edit, OptEdit, apply_edit}`, `bank_state::Op`, `ground_state::{Op, add_ground_item, remove_ground_item}`.

**Rulings:**
- H4/U9. **Ruling:** README rewrites:
  - The Display bullet: the monitor's width in points at the system scale; the window only without a monitor size; decided once. On Android: 100/125 %.
  - New "Files in a newer version" bullet: read only, asked once, Continue applies to every account's file in that version, Not now until Edit anyway….
  - The hold settings: 0–1000 ms, 0 = drag at once, touch screens.
  - "scrolling never moves anything" qualified: "with a hold above 0".
  - Desktop keys: Ctrl+= / Ctrl+- / Ctrl+0, Ctrl+Shift+Z, and in Swaps the arrows, Enter and Delete.
  - The screenshots paragraph: `.superpowers/shots/`, the one filter.
- Paragraphs requested by earlier tasks (no new finding ids; they finish H1, V-1, V-2, V-3, V-7, V-9, User-S4 and User-S5):
  - Storage: the cache is safe to delete; settings live in `settings/` (Android `no_backup/settings`) and move there from older builds.
  - The check gate: `core.hooksPath`, `--strict`/`--full`, the skip summary.
  - Build: `source scripts/android-env.sh`, then `scripts/build-apk.sh` (16 KB check), replacing the export list.
  - Install: bump the patch version per APK; back up `signing`; `adb install -r -d` to downgrade.
  - Logs: Android `log.txt` and Copy log.
  - Copy settings: the per-file ticks.
  - Known limits: "Device checks: not yet recorded (see docs/device-checklist.md)", to be replaced with the outcome.
- Safe-open-trust. **Ruling:** no code change. README and `sync-folder.md` get one sentence: the sync folder holds account names and bank tags, and apps with storage access can read and change it. A changed copy is still format- and version-checked before any write — cost: none.
- H5. **Ruling:** in `todo.md`: step 6 done; this plan is the active plan; open items for the device checklist, a private remote (User-S3) and the emoji-icon-font sources before any public release (Safe-S2). "The specs describe the app as built" becomes "…as built, with the Superseded notes". The two spec lines get "Superseded (2026-12-17): …" notes, and the theme spec's Quill 8 line is updated.
- H6/S2-11. **Ruling:** split `widgets.rs` by the review's groups with `pub(crate) use` re-exports in `widgets/mod.rs`, so no call site changes. Moves only, no edits inside the bodies — cost: one large diff, reviewable as moves (`git diff -M --color-moved`).
- H7. **Ruling:** split `App::layout` into `layout_compact` and `layout_wide`, and `widgets::menu` into `menu_place` (position and size) and `menu_draw`. The other eleven long functions wait until they are next touched — why: splitting untouched, tested UI code is churn — cost: they stay long.
- H8/S2-12. **Ruling:** the three structs above. Moves only; the doc comment on zoom feedback moves onto `Display` — cost: none.
- H9. **Ruling:** one `#[cfg(test)] fn file_for_test<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, key: &'static str, item: T)` and `fn filed_for_test<T: Clone + Send + Sync + 'static>(ctx, key) -> Vec<T>`. The three note functions keep their names and call it — cost: none.
- H10. **Ruling:** no code change: the `KEYS_MADE` hook is `#[cfg(test)]`, compiles out of every non-test build, and pins the key memo's performance — cost: one test-only line in a hot function.
- H11. **Ruling:** no code change: the index + clone + count selection is correct, covered, and settled every frame. A rewrite would touch the swaps view's core state for no user-visible gain — cost: `settle`/`keep_selected` stay order-dependent (their doc says so).
- H13. **Ruling:** `ItemsError` in osrs-items as above. The editor keeps `String` errors at its own boundaries and maps `ItemsError` with `to_string()`. Settings shows "offline" for `Network` — cost: none.
- S2-10. **Ruling:** move the domain commands and their tests into `swaps_state.rs`, `bank_state.rs` and a new `ground_state.rs`. Views call `session.commit(|m| …)` with them. `session.rs` tests import the state modules, not `ui::*`. The `#[path]` mounting of the 16 `app_*_tests.rs` files (a note in the review, not a finding) stays as it is.
- E9. **Ruling:** no code change: the review measures it at well under 1 ms per frame, and frames run only on input. Profile first if it's ever reported — cost: none.

- [ ] **Step 1: Write the failing tests**

```rust
fn fetch_pages_tells_network_from_format()        // page → Err(ItemsError::Network(_)) passes through; body "not json" → Err(ItemsError::Format(_))
fn session_tests_do_not_import_ui()               // include_str!("session.rs") has no "crate::ui::"
fn widgets_reexports_keep_every_name()            // compile-time: the existing call sites build unchanged (the build is the test)
```
- [ ] **Step 2: Run and watch them fail** — `cargo test -p osrs-items fetch_pages_tells` and `cargo test -p bankstander session_tests_do_not`. Expected: FAIL.
- [ ] **Step 3: Implement** the refactors, one commit each: ItemsError; S2-10 moves; widgets split; `layout`/`menu` splits; App structs; H9 helper. Run `cargo test -p bankstander` after each, expecting PASS with the test count unchanged (compare `cargo test -- --list | wc -l` before and after).
- [ ] **Step 4: Write the docs** (README, `sync-folder.md`, `todo.md`, specs) per the rulings. Check every README path and key against the code (`grep` each one).
- [ ] **Step 5: Run** `bash scripts/check.sh --full`. Expected: green, no skips.
- [ ] **Step 6: Commit** (separate commits: each refactor; then the docs)

```bash
git add README.md sync-folder.md docs/todo.md docs/superpowers/specs/2026-12-02-bankstander-design.md docs/superpowers/specs/2026-12-02-bankstander-theme-design.md
git commit -m "Docs: README matches the app (versions, holds, size, storage, build); todo and specs brought in line"
```

---

## Coverage

| Finding | Task | | Finding | Task | | Finding | Task |
|---|---|---|---|---|---|---|---|
| H1 (Important) | 3 | | E1 | 5 | | S2-7 | 1 |
| S2-1 (Important) | 1 | | E2 | 5 | | S2-8 | 1 |
| V-1 (Important) | 5 | | E3 | 1 | | S2-9 | 1 |
| V-2 (Important) | 5 | | E4 | 3 | | S2-10 | 8 |
| V-3 (Important) | 6 | | E5 | 7 | | S2-11 | 8 |
| W-1 | 1 | | E6 | 7 | | S2-12 | 8 |
| W-2 | 2 | | E7 | 1 | | S2-13 | 7 |
| W-3 | 1 | | E8 | 2 | | V-4 | 6 |
| W-4 | 2 | | E9 | 8 | | V-5 | 6 |
| W-5 | 1 | | E10 | 7 | | V-6 | 4 |
| W-6 | 2 | | H2 | 3 | | V-7 | 4 |
| W-7 | 4 | | H3 | 3 | | V-8 | 1 |
| W-8 | 1 | | H4 | 8 | | V-9 | 5 |
| W-9 | 1 | | H5 | 8 | | V-10 | 5 |
| W-10 | 1 | | H6 | 8 | | V-11 | 6 |
| P1 | 4 | | H7 | 8 | | V-12 | 6 |
| P2 | 4 | | H8 | 8 | | U1 | 2 |
| Safe-S1 | 4 | | H9 | 8 | | U2–U8 | 7 |
| Safe-S2 | 4 | | H10 | 8 | | U9 | 8 |
| Safe-open-logs | 1 | | H11 | 8 | | U10 | 6 |
| Safe-open-trust | 8 | | H12 | 7 | | U11, U12, U13 | 7 |
| S2-2 | 2 | | H13 | 8 | | User-S1 | 2 |
| S2-3 | 3 | | H14 | 6 | | User-S2 | 7 |
| S2-4 | 3 | | S2-5 | 3 | | User-S3 | 5 |
| S2-6 | 3 | | | | | User-S4 | 5 |
| | | | | | | User-S5 | 7 |

5 Important + 78 Minor = 83 ids. Per task: 1 → 14, 2 → 7, 3 → 8, 4 → 7, 5 → 8, 6 → 7, 7 → 17, 8 → 15.
