# Whole-codebase review fixes — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the 13 Important findings and the cheap Minor findings of the whole-codebase review, data safety first.

**Architecture:** No new features. Fixes land where the review points (file:line in the report). Two structural changes: one `Session::commit` entry point for model edits, and an egui-free controller that takes the jobs and session lifecycle out of `AccountsScreen`.

**Tech Stack:** Rust workspace, egui/eframe 0.35, egui_kittest; osrs-sync MemFs tests; Android via cargo-apk (Java in crates/bankstander/java).

**Spec:** `docs/reviews/2026-12-16-full-review.md` (the review: each finding has file:line, scenario and suggested fix). The UX design `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md` and the rulings log `docs/superpowers/rulings/2026-12-16-ux-overhaul-rulings.md` stay binding for behaviour.

## Decisions (for the rulings log)

1. **Keep my edits = three-way merge.** preferences2.dat: start from the file on disk now and apply only the user's changes (relative to the session baseline) per area: bank tags/layouts (keys 0x0565–0x05b3 and their records) and the hidden ground items list (kind-3 tail). Any other game setting comes from disk. Swap files: merge by line keyed by `same_menu` — lines the user changed/added/removed apply to the disk version; untouched lines come from disk. Ask "Keep my edits / Use the game's" only when the same tag/list/line changed on both sides; then "Keep my edits" takes the user's version of only those records. The dialog wording says what happens; a backup is still made first.
2. **Damage check matches the parser.** `looks_damaged` accepts a `1\r` header (CRLF); keeps the final-newline check (it catches a game mid-write). A BOM stays rejected (the parser rejects it too). The real PC client writes LF (checked on this PC).
3. **Backups default stays Forever.** The user chose "forever or the last N (N ≥ 5)"; changing the default could delete backups. Not changed.
4. **CI = a local check script + pre-commit hook.** The repo has no remote; a hosted CI file would never run. `scripts/check.sh` runs fmt check, clippy, tests, `cargo deny check`, and `cargo apk check` when the Android env is present; `scripts/install-hooks.sh` installs it as a pre-commit hook (opt-in).
5. **Linux/macOS data dir:** `$XDG_DATA_HOME/bankstander` (else `~/.local/share/bankstander`) on Linux, `~/Library/Application Support/bankstander` on macOS; Windows unchanged (`%LOCALAPPDATA%`). No new dependency.
6. **AccountsScreen split:** steps 1–2 of the review's three (controller owns jobs + session lifecycle; AccountsScreen becomes UI over it). Settings sections move to `ui/settings`. The `App ↔ accounts` import cycle goes.
7. **Not changed (rulings):** `swaps.rs` split (view reads private editor state — after this plan if still wanted); icon texture eviction (bounded by items shown, ~1–2 MB); ureq 2.x (no advisories); jni 0.21 vs 0.22 duplicate (bump when next touching android.rs); phone screen reader (documented limit); i18n (personal tool).

## Global Constraints

- Never weaken step 2 save safety: backup before every write; the Save check covers edited kinds (any difference from the original, damaged or not, is a conflict); Restore writes only the set's kinds; undo bound to revisions; drafts survive.
- `cargo test --workspace` green with no warnings; `cargo clippy --workspace --all-targets` clean; `cargo apk check -p bankstander-android` when Android/Java is touched (`source C:/Users/me/.claude/jobs/5efc436a/tmp/apkenv.sh` first; never print env values or the keystore password).
- UI checks only through egui_kittest; never launch the app. Never commit Jagex data. No attribution lines in commits. User-visible behaviour and accessible names pinned by tests stay unless a task says otherwise.

## Review Focus

1. Keep my edits with the game having changed other settings in preferences2.dat → those settings survive; with the game having changed the same tag → asked, and the answer is honoured. Test: Task 1 `keep_mine_keeps_the_games_other_settings`, `keep_mine_asks_when_both_changed_a_tag`.
2. A save running while an edit lands → the edit is never lost (Session::commit). Test: Task 2 `edit_during_save_survives`.
3. The controller split keeps every existing accounts/session test green without weakening assertions.
4. The check script passes on this PC as-is.
5. Drafts on Linux/macOS land in a persistent folder.

---

### Task 1: Data safety: three-way Keep my edits, damage check, small data fixes

**Files:** `crates/bankstander/src/session.rs`, `crates/bankstander/src/ui/accounts/mod.rs` (conflict dialog), `crates/osrs-formats/src/{prefs.rs,tags.rs,swaps.rs}` (merge helpers), `crates/osrs-sync/src/{ops.rs,synced.rs}`, `crates/bankstander/src/bank_state.rs`, `crates/osrs-{items,menus,fonts}/src/lib.rs`, tests beside them.

**Interfaces:** Produces `Session::merge_with_disk(&mut self, kind, disk: &[u8]) -> Merge { clean: bool, clashes: Vec<String> }` (or equivalent) used by the conflict path; `osrs_formats` merge helpers for prefs areas and swap lines.

- [ ] Tests first (RED): `keep_mine_keeps_the_games_other_settings` (prefs: game changed an unrelated setting record and the user edited a tag → saved file has both); `keep_mine_merges_swap_lines` (game added a line, user edited another → both); `keep_mine_asks_when_both_changed_a_tag` (same tag changed both sides → asked; Keep mine → user's tag, game's other changes kept); `crlf_swap_file_is_not_damaged` (osrs-sync); `hide_then_unhide_ground_item_is_clean` (review Minor: no phantom unsaved); `unparsable_synced_record_is_kept` (Minor); `huge_tag_row_does_not_overflow` (Minor: saturating + clamp); `write_tags_keeps_unlisted_slots` (Minor: only remove slots of tags the user deleted); caches written via one atomic helper that syncs before rename (Minor).
- [ ] Implement per Decision 1–2 and the review's suggested fixes. Conflict dialog text: "The game changed this file too. Your edits are kept; the game's other changes are kept as well." when clean; ask only on clashes, naming the clashing tags/lines.
- [ ] `cargo test --workspace`, clippy; commit `Editor: Keep my edits merges with the game's changes; CRLF swap files aren't damaged; small data fixes`.

### Task 2: One entry point for model edits; lighter drafts

**Files:** `crates/bankstander/src/session.rs`, `ui/swaps.rs`, `ui/bank/mod.rs`, `ui/ground.rs`, `ui/accounts/mod.rs` (writes to `original`), `drafts.rs`.

**Interfaces:** Produces `Session::commit(kind, area, snack, |model| -> Result<..>)` (undo step + revision bump + note_edit in one place); `*_mut` and `original` become private (or `pub(crate)` with one documented exception).

- [ ] Tests first: `edit_during_save_survives` (an edit committed while a save job runs is not overwritten when the save completes); a compile-level guarantee (no `*_mut` outside session.rs — grep in the report); `draft_snapshot_excludes_undo_stack` (efficiency Minor: drafts don't clone undo steps) and the triple model clone reduced to one where trivial.
- [ ] Commit `Editor: one commit path for every model edit; drafts without the undo stack`.

### Task 3: AccountsScreen → controller + UI

**Files:** new `crates/bankstander/src/controller.rs` (or `accounts/controller.rs`), `ui/accounts/mod.rs`, `ui/settings.rs`, `app.rs`.

**Interfaces:** `Controller` (egui-free: job runner, Job enum, poll → events, open/save/reload/conflict/draft lifecycle, retention/log/folders state); `AccountsScreen` keeps only UI state; `App` owns the controller; no `app ↔ accounts` cycle.

- [ ] Move code (prefer moving over rewriting); split `poll_job` into one handler per Job variant sharing a `finish_run` helper for the repeated run/toast/log steps; turn the hand-synced clusters (the three remove-undo tuples etc.) into typed state.
- [ ] Every existing test stays green with unchanged assertions (test hooks may move). Commit `Editor: accounts controller apart from the Accounts screen`.

### Task 4: Checks, tests and portability

**Files:** `scripts/check.sh`, `scripts/install-hooks.sh`, `crates/osrs-sync/src/fs.rs` tests, `crates/osrs-sync/src/backup.rs` (injectable clock or name source), `app_session_bar_tests.rs`, the five ignored tests, `crates/bankstander/src/lib.rs` (data dir), `file_log.rs`.

- [ ] `scripts/check.sh` + hook installer (Decision 4), run it once green.
- [ ] `write_atomic` failure tests: rename onto a read-only destination / a destination held open (Windows), temp cleaned up, original intact, error returned.
- [ ] Replace the two 1.1 s sleeps with an injected clock/name source (no real waiting).
- [ ] Each ignored test gets `#[ignore = "needs …"]` with its reason; the README lists how to run them.
- [ ] Data dir per Decision 5 with a unit test of the path choice; file log keeps logging (or retries) when rotation's rename fails.
- [ ] Commit `Checks script and hook; atomic-write failure tests; no real sleeps; data dir on Linux and macOS`.

### Task 5: Docs and small user-facing fixes

**Files:** `README.md`, `sync-folder.md`, `docs/todo.md`, `build.rs` comment, stale code comments, `.gitignore`, `crates/bankstander/src/{app.rs,session.rs}` (unencodable message), `crates/osrs-sync/src/rootfs.rs` (error strings), Licences screen (data attribution), panic hook.

- [ ] README and sync-folder.md describe the app as it is now (live-first editing, Save/backups/Restore, drafts, undo, Copy settings, adaptive layout, check script); remove Sync/Pull/Push vocabulary; fix the screenshot path; `docs/todo.md` points at this plan and drops done items.
- [ ] `.gitignore`: `*.keystore`, `*.jks`, `*.password`.
- [ ] "Can't save" names the offending text and where (tag/swap/item); test.
- [ ] Root errors prefixed "Root access failed: …" (details kept); test pins.
- [ ] Licences screen: "Item data: OSRS Wiki (CC BY-NC-SA 3.0); icons: RuneLite" line; test.
- [ ] Panic hook logs location only, not the message (privacy Minor) — or the message only in debug builds.
- [ ] Commit `Docs match the app; clearer errors; data attribution`.
