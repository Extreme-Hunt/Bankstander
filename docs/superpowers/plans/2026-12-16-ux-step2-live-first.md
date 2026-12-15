# UX step 2: live-first — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Edit each account's game files directly. Accounts home and Settings replace the Sync screen, a session bar with Save sits on every screen, "Copy settings to accounts…" replaces Push, restores go straight to the game, and swap lines get context labels.

**Architecture:**
- **osrs-sync:** gains two public operations (`pull_account`, `restore_to_game`) and one public check (`check_closed`), built from the existing private code.
- **Session:** gains an edit counter (by area) and a disk check.
- **UI:**
  - `ui/sync/` is renamed `ui/accounts/` and keeps its job machinery.
  - App-level sections move into a new `ui/settings.rs`.
  - A new `ui/session_bar.rs` holds the bar, the job strip and the toasts.
  - Existing functions are moved, not rewritten, wherever the plan allows.

**Tech Stack:** Rust 1.100.1 (GNU toolchain), egui/eframe 0.35, egui_kittest; Android via cargo-apk (NativeActivity + Java UI in `crates/bankstander/java`).

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md`, section "Step 2: live-first", with all its sub-sections. A code map of the current tree, with file:line for every function named below, is at `.superpowers/sdd/step2-codemap.md`. It is a scratch aid, not committed. Read the parts your task touches.

## Global Constraints

- **Tests.** Every task keeps `cargo test --workspace` green. After touching Android-only code (`#[cfg(target_os = "android")]`, `android.rs`, Java), say so in the report. UI checks run only through egui_kittest: never launch the app, and never use OS-level input.
- **Commits.** No attribution, Co-Authored-By or Claude-Session lines.
- **Data.** Never commit Jagex data. Fixtures stay "Test Main" / "Test Alt".
- **Safety rules that must hold after every task:**
  - Nothing writes a game file without a backup first.
  - Nothing writes while the game runs. `Refused::GameRunning` stays, with its Force close offer.
  - Copying never creates `users/<id>`.
- **Accessible names.** Renaming one means updating every test that queries it, in the same task. Tests for removed features are deleted or rewritten in the task that removes the feature, never left failing.
- **Exact copy.** Spec strings are verbatim:
  - **Screens:** "Accounts", "Settings".
  - **Session bar:** "No account open", "Choose account", "● {n} change(s)", and the toast "Saved to the game · backup {time}" with "Restore".
  - **Refusal toast:** "Not saved: the game is running", with "Force close" and "Retry".
  - **Account menu:** "Copy settings to accounts…", "Backups…", "Remove from list…", "Delete…", "Edit live" is not used (cards open on tap).
  - **Places:** "Personal" (u0), "Work" (u10), "PC" (pc).
  - **Wording:** "Shift-click swaps" for alt swaps, and "Move to bottom".
- **Words that must disappear from the visible UI:** "current/", "Copy in current/", "Game folder", "Pull", "Push", "u0", "u10". Tests assert it.

## Rulings made while planning

- **Accessible names use the visible labels.** They say "Test Main · Personal", not "· u0". The spec's "ids stay in accessible names" is read as the account *id* digits that the label already carries when names clash. The Results log keeps "u0"/"u10" in its run lines. Cost if wrong: screen-reader users don't hear the profile tag.
- **Settings is a screen.** `Screen::Settings` is reached by a gear button at the end of the screen bar, and it is not in the Ctrl+1..4 tab set. Back from Settings goes to Accounts.
- **Desktop.** Desktop keeps "Open folder…" and the "Backups folder" chooser (the old bankstander folder) in Settings. A folder opened this way is a `SaveTarget::Folder` session. The session bar names it by its path.
- **Coming back to the app.** This is detected as egui's `ViewportInfo::focused` changing from false to true (`ctx.input(|i| i.viewport().focused)`). It is checked every frame in `App`. On Android the activity's focus change reaches egui the same way. If the Task 7 implementer finds it doesn't, they use the existing Android lifecycle path in `android.rs` (where drafts are flushed on pause) and say so.
- **The change sheet.** It is a small modal listing "Swaps: n · Shift-click swaps: n · Bank tags: n · Ground items: n", with Discard as a danger action. Areas with 0 changes are left out.

## Review Focus

1. **A Copy target is the open account and has unsaved edits.** The user is asked to save or discard first. Afterwards the session reloads, and the count and draft are cleared. Pinned in Task 5.
2. **Save while the game runs.** Nothing is written, and the refusal toast stays with Force close and Retry. Retry saves once the game is closed. Pinned in Task 3.
3. **Restore when the backup's account is open with unsaved edits.** The user is asked first. Restore never silently drops edits. Pinned in Task 4.
4. **Start-up when the last account is gone, or root is denied.** Nothing opens, and the Accounts home says why in one line. Pinned in Task 7.
5. **The game changed a file the user also edited.** Save stops with "Keep my edits / Use the game's / Cancel", and only that file is affected. Pinned in Task 7.

---

### Task 1: osrs-sync — one-account pull, restore to the game, closed check

**Files:**
- Modify: `crates/osrs-sync/src/ops.rs` (`pull_accounts` ~341, `ensure_closed` ~95), `crates/osrs-sync/src/restore.rs` (~48), `crates/osrs-sync/src/lib.rs` (re-exports ~24-29)
- Test: the `mod tests` in those files (MemFs)

**Interfaces:**
- Produces: `pub fn pull_account(fs: &dyn Fs, l: &Layout, a: &AccountId, now: DateTime<Utc>) -> Result<Report, Refused>`. It is the per-account body of `pull_accounts`, factored out and shared, so `pull_accounts` calls it. It needs root. It is refused when the account is removed or not discovered (`Refused::NothingToPull` if a suitable variant exists; otherwise add `Refused::UnknownAccount`). It then runs `retention::after`.
- Produces: `pub fn check_closed(fs: &dyn Fs) -> Result<(), Refused>`, the public form of `ensure_closed`. Keep `ensure_closed` as is, or make it call this.
- Produces: `pub fn restore_to_game(fs: &dyn Fs, l: &Layout, a: &AccountId, set: &BackupSet, now: DateTime<Utc>) -> Result<Report, Refused>`. It works as follows:
  1. `check_closed` first, so nothing is written while the game runs.
  2. Then the existing `restore` (backup to copy).
  3. Then `push(fs, l, &PushSource::From(a.clone()), &[a.clone()], now)`, which backs up the game files first.
  4. Both reports are merged in that order. If the restore part has a failure, the push is not run.
- Produces: `pub fn game_set_of(sets: &[BackupSet], at: DateTime<Utc>) -> Option<&BackupSet>`. It returns the round-1 set with `at` equal to the given time (the game files' set of a save). The editor uses it to find a save's restore point.

- [ ] **Step 1: Write the failing tests.**
  - `pull_account_copies_only_that_account`: two accounts on u0. After `pull_account` for one, only its `current/<key>/` files exist, and a round-1 backup of the previous copy exists if there was one.
  - `pull_account_refuses_unknown_and_removed`.
  - `restore_to_game_refuses_while_running`: with `MemFs::set_running(true)`, the result is `Err(Refused::GameRunning)` and no file under `current/` or the game folder changed.
  - `restore_to_game_writes_the_backup_into_the_game`: save twice, then restore the first save's round-1 set. The game file bytes equal the first set's bytes, and a new backup of the pre-restore game files exists.
  - `game_set_of_picks_round_one`.
- [ ] **Step 2: Run them and confirm they fail.** Run `cargo test -p osrs-sync pull_account restore_to_game game_set_of`. Expected: FAIL (they don't compile).
- [ ] **Step 3: Implement as in the Interfaces block.** Factor the per-account loop; don't copy it.
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass, including the existing `pull` tests.
- [ ] **Step 5: Commit.** `git commit -am "Sync: pull one account, restore a backup into the game, public closed check"`

### Task 2: Session — edit count by area, disk check

**Files:**
- Modify: `crates/bankstander/src/session.rs`; the three write points `ui/swaps.rs` (`apply_edit` ~163), `ui/bank/mod.rs` (`commit` ~298), `ui/ground.rs` (`commit` ~181)
- Test: `session.rs` tests; the existing app tests stay green

**Interfaces:**
- Produces: `#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub enum Area { Swaps, ShiftSwaps, BankTags, GroundItems }`, with `pub fn label(self) -> &'static str` returning "Swaps", "Shift-click swaps", "Bank tags" and "Ground items".
- Produces on `Session`:
  - `pub fn note_edit(&mut self, area: Area)`: increments that area's count. Callers call it right after the real change at each write point.
  - `pub fn changes(&self) -> usize`: the sum.
  - `pub fn changes_by_area(&self) -> Vec<(Area, usize)>`: non-zero areas only, in the enum's order.
- **When the counts change:**
  - They reset in `load`, `discard`, `adopt_saved` and after a save's reload.
  - `apply_edits` (draft restore) counts 1 per file restored, in that file's area. `Preferences2` counts as BankTags.
  - Any area whose file now encodes equal to its baseline counts 0 in `changes_by_area`/`changes`, which uses the existing `encode()`/baseline compare per file kind. Swaps→EntrySwaps, ShiftSwaps→EntrySwapsAlt, and both BankTags and GroundItems→Preferences2: both are zeroed when Preferences2 equals its baseline.
- Produces: `pub fn changed_on_disk(&self, fs: &dyn Fs, l: &Layout) -> Vec<FileKind>`: kinds whose current disk bytes (`file_path(l, &self.source, k)`) differ from `self.original[k]`, or that appeared or disappeared. Read errors count as "not changed", so a flaky read never reloads.
- Produces: `pub fn reload_kinds(&mut self, fs: &dyn Fs, l: &Layout, kinds: &[FileKind])`: re-reads just those kinds (parsed, original and baseline), clears their marks and counts, and bumps the revision.

- [ ] **Step 1: Write the failing tests** (session.rs, MemFs, fixtures):
  - `edit_count_by_area`: two swaps edits and one ground edit give `changes() == 3` and `[(Swaps,2),(GroundItems,1)]`.
  - `edit_back_to_baseline_counts_zero`.
  - `count_resets_on_discard_and_load`.
  - `changed_on_disk_sees_game_writes`: write new bytes to the game prefs file, and the result is `[Preferences2]`.
  - `reload_kinds_keeps_other_edits`: with a swaps edit, reload Preferences2. The swaps edit and its count stay.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Add the `note_edit` calls at the three write points. Swaps passes `Area::ShiftSwaps` when `alt`. Bank's commit passes BankTags and Ground's passes GroundItems.
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: count edits by area; see game files that changed on disk"`

### Task 3: Session bar, job strip, toasts; Save without a confirm

**Files:**
- Create: `crates/bankstander/src/ui/session_bar.rs` (the bar, the change sheet, the job strip, toasts)
- Modify: `crates/bankstander/src/app.rs` (`screen_bar` ~380, `layout` ~581, `frame_ui`), `crates/bankstander/src/ui/sync/mod.rs` (Save path `save_confirm`/`request_save`/`Action::Save`, spinner row ~1686, Save/Discard buttons in `editing_section`), `ui/mod.rs`
- Test: new `crates/bankstander/src/app_session_bar_tests.rs` (register it like the other `app_*_tests.rs`); update `app_drafts_tests.rs` (the `1\u{a0}unsaved` badge) and tests that press the Sync screen's "Save"

**Interfaces:**
- Consumes: `Session::changes`, `changes_by_area` (Task 2).
- Produces: `pub(crate) struct Toasts`, held by `App`, with:
  - `push(&mut self, t: Toast)` and `ui(&mut self, ctx)`;
  - `Toast { text: String, kind: ToastKind::{Ok, Failed}, action: Option<(&'static str, ToastAction)> }`;
  - `Ok` toasts fade after 4 s, `Failed` ones stay until dismissed (✕).
- Produces: `ToastAction::{RestoreSave { account: AccountId, at: DateTime<Utc> }, ForceClose, RetrySave, ShowResults}`. `RestoreSave` is handled in Task 4. Until then it opens the account's Backups… dialog.
- Produces: `SyncScreen::save_now(&mut self, ctx, ws: &mut Option<Workspace>)`. It starts the save job directly, with no confirm. It does nothing unless `ws` has `changes() > 0`, no job runs, and `encode()` is Ok.
- Produces: `SyncScreen::save_blocker(&self, ws: &Option<Workspace>) -> Option<String>`. It returns the reason Save is disabled: "Nothing to save", "Busy: {job}", or "Can't save: {encode error kind}" (the private-safe wording from `Session::save`). Unreadable files don't block Save; they're simply not written, as today.
- Produces: `SyncScreen::job_label_any(&self) -> Option<&str>`. It works on every platform and feeds the job strip.

**Behaviour (spec "Session bar"):**
- **The bar.** It goes in `egui::Panel::top` under the screen tabs, on every screen except Settings: `[{account label} ▾]  ● {n} change(s)  [Save]`.
  - **Account chip.** It shows `describe(..)` of the open source ("Test Main · Personal"). It reads "No account open" when there is none. Tapping it switches to Accounts.
  - **Change pill.** It appears only when n > 0. Tapping it opens the change sheet: a list of `changes_by_area` lines plus a danger "Discard" (the existing Discard path, `danger: true`).
  - **Save.** Primary, enabled iff `save_blocker` is None. Its tooltip, or the change sheet, shows the blocker. Ctrl+S calls `save_now`.
- **The job strip.** It is a `Panel::bottom` one-liner with a spinner and the label, plus on Android "(grant the root prompt if asked)", shown while a job runs. The spinner row at the top of the Sync scroll area is removed.
- **When a save finishes.**
  - On success with a backup: push the toast `Saved to the game · backup {HH:MM}` with action `("Restore", RestoreSave)`. `{HH:MM}` is the job's `now()` in local time; the save job must record its `now` in `Job::Saved`.
  - For a `Folder` source: push `Saved · backup {HH:MM}` with no action.
  - On `Refused::GameRunning`: push a Failed toast "Not saved: the game is running" with actions Force close and Retry. Retry calls `save_now`. A toast may have two actions, so make `action` a `Vec` (≤2).
  - On other failures: a Failed toast with the first failed line, plus "Details" (`ShowResults`), which switches to Accounts (Settings after Task 6) and scrolls the Results into view.
- **Removed.** The "N unsaved" label, and the Save/Discard buttons and "Unsaved: …" line in "Open for editing", are removed.
- **Kept.** `save_confirm` is deleted. "Save and push" keeps working through `Action::SaveThen` until Task 5 replaces Push.

- [ ] **Step 1: Write the failing tests** (`app_session_bar_tests.rs`, using the `phone_on` / `harness` helpers):
  - `bar_shows_account_and_count`: open Test Main's game. The chip reads "Test Main · u0 game" or its current describe text; Task 6 renames it. One edit shows "● 1 change" and two edits show "● 2 changes".
  - `save_is_one_tap`: after an edit, pressing the bar's Save writes the game file (MemFs bytes changed). No dialog appeared, and a toast starting "Saved to the game · backup " with a "Restore" button exists.
  - `save_disabled_reason`: with no edits Save is disabled. With an unencodable edit it is disabled, and the change sheet shows "Can't save: ".
  - `game_running_toast_stays_with_retry`: `set_running(true)`, then Save. The toast "Not saved: the game is running" is still there after 10 s of frames. Then `set_running(false)` and Retry, and the file is written.
  - `job_strip_on_every_screen`: with a held job (`start_held_job_for_test`), the strip label shows on Swaps and Bank.
  - `change_sheet_discard_is_danger`: the sheet's Discard opens a danger dialog, and Enter cancels.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement as above.** Update the existing tests that pressed "Save" on the Sync screen, or that expected the save confirm, so they use the bar's Save, which has the accessible name "Save". Replace the `1\u{a0}unsaved` assertions with "● 1 change".
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: session bar with one-tap Save, job strip and toasts"`

### Task 4: Restore straight to the game

**Files:**
- Modify: `crates/bankstander/src/ui/sync/dialogs.rs` (`backups_dialog` ~237, the restore Confirm ~278-294), `ui/sync/mod.rs` (`start_restore` ~1204, consts `RESTORE_BACKS_UP`/`RESTORE_NOT_GAME` ~224, `poll_job` `Job::Restored`), `ui/session_bar.rs` (`ToastAction::RestoreSave`)
- Test: `app_accounts_tests.rs` (the restore tests), `app_session_bar_tests.rs`

**Interfaces:**
- Consumes: `osrs_sync::{restore_to_game, game_set_of, list_backups}` (Task 1); `Toasts`, `ToastAction::RestoreSave` (Task 3).
- Produces: `SyncScreen::ask_restore_to_game(&mut self, ctx, ws: &Option<Workspace>, a: AccountId, set: BackupSet)`. It shows the confirm "Restore {name}'s files from {time} to the game?", with the set's files listed (`set_file`), plus "The game's current files are backed up first." Button "Restore".

**Behaviour:**
- **Backups… list.** It shows only round-1 sets: the game files' sets, and copy sets of a pull or restore are hidden. Hint line: "Tap a time to put those files back into the game."
- **Unsaved edits.** If the account is open with unsaved edits (`changes() > 0`), the confirm becomes the choice "Save first" (primary: save, then restore), "Discard and restore" (danger) or Cancel.
- **The job.** `restore_to_game`, then reload the open session if it is that account. That clears the counts and the draft (`drafts.discarded`). Then a toast: "Restored {name} from {time}", or on refusal "Not restored: the game is running" with Force close.
- **Toast Restore.** `ToastAction::RestoreSave{account, at}` lists the backups (job), finds `game_set_of(at)`, and opens the same confirm. If the set is gone (pruned), it toasts "That backup is no longer kept".
- **Removed copy.** `RESTORE_NOT_GAME` and every "copy in current/" wording in the restore path go.

- [ ] **Step 1: Write the failing tests.**
  - `restore_puts_backup_into_the_game` (phone, MemFs): edit, Save, edit, Save. Then Backups… → the first time → Restore. The game file bytes equal the first save's, and only round-1 rows are listed.
  - `restore_asks_when_open_account_has_edits`: open, edit, then Backups… → time. The dialog offers "Save first" and "Discard and restore".
  - `toast_restore_opens_the_confirm`: Save, then tap the toast's Restore, and the confirm title starts "Restore Test Main".
  - `restore_refused_while_running`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Rewrite the existing restore tests in `app_accounts_tests.rs` that asserted copy-only restores.
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: restore a backup straight into the game"`

### Task 5: Copy settings to accounts (replaces Pull and Push)

**Files:**
- Modify: `crates/bankstander/src/ui/sync/dialogs.rs` (`PushDialog`, `push_dialog` ~187), `ui/sync/mod.rs` (`open_push` ~1030, `check_push` ~1048, `push_confirm` ~1095, `SyncOp`, `actions_section` ~2046, `phone_sync_buttons` ~2085, `ask_pull`/`pull_confirm`, `op_titles`)
- Test: `app_accounts_tests.rs` (rewrite the Pull/Push tests as Copy tests), `app_layout_tests.rs` (the push dialog layout test ~306), `app_retention_tests.rs` (the "Pull" presses: use a Save or a Copy to make backups instead)

**Interfaces:**
- Consumes: `osrs_sync::{pull_account, check_closed, push, push_conflicts}` (Task 1, existing).
- Produces: `SyncScreen::open_copy(&mut self, from: AccountId)`. Its dialog `CopyDialog { from, targets: Vec<(AccountId, bool)> }` lists the other accounts on this device, none ticked.
- Produces: `SyncOp::Copy { from: AccountId, to: Vec<AccountId> }`. Its job runs `pull_account(from)`, stops on refusal or any failure, then runs `push(PushSource::From(from), to)`. Its title is "Copy {from} to {n} account(s)".

**Behaviour (spec "Copy settings to accounts…"):**
- **The dialog.** Title "Copy {name}'s settings". Line "Swaps, shift-click swaps, bank tags and ground items (all three files) go to:". Checkboxes are the target labels, none ticked. Button "Next" is enabled when at least one target is ticked.
- **Next, in this order:**
  1. A job runs `check_closed`. If the game runs, a toast "Close the game first" with Force close appears and nothing else happens.
  2. If a target is the open account with unsaved edits, the user chooses "Save first" or "Discard" before continuing.
  3. `push_conflicts` runs.
  4. The confirm shows: title "Copy {from} to {targets joined}?", the conflict lines first ("{label}: {file} changed in the game since the last copy; copying replaces those changes"), the per-file list folded in a `collapsible` "Files", and the button "Copy".
- **Unsaved edits on the source.** If the source is the open account with unsaved edits, the confirm offers "Save and copy" (primary; save then copy, as `SaveThen` does) and "Copy without them".
- **Afterwards.** If a target is the open account, it is reloaded (counts and draft cleared). Then a toast "Copied to {n} account(s)", or a Failed toast with Details.
- **Removed:** "Pull", "Push…", "Pull PC", "Push PC…", `ask_pull`, `pull_confirm`, `PULL_*` consts, the `actions_section` and `phone_sync_buttons`. `SyncOp::Pull`/`PullPc`/`Push` stay only if Copy uses them internally; otherwise delete them. Desktop's "bankstander folder … Choose…" row moves to Settings in Task 6. Until then it stays where it is.
- **Where Copy opens.** Until Task 6 adds the ⋯ menu, Copy is opened from a "Copy settings…" button in each account's row, with the accessible name "Copy settings from {label}".

- [ ] **Step 1: Write the failing tests** (phone MemFs, two or three accounts):
  - `copy_writes_targets_only_and_backs_up`: Test Main → Test Alt. Test Alt's game files equal Test Main's (with Test Alt's own name kept in preferences2, as push does), a backup of Test Alt's old files exists, and Test Main is unchanged.
  - `copy_none_ticked_by_default`: Next is disabled until a tick.
  - `copy_refused_before_confirm_while_running`: `set_running(true)`, then Next. A toast "Close the game first" appears, and no confirm.
  - `copy_into_open_account_with_edits_asks_first`.
  - `copy_source_with_edits_offers_save_and_copy`.
  - `no_pull_or_push_left`: on the phone and on desktop, no widget's label contains "Pull" or "Push".
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Migrate the end-to-end tests in `app_accounts_tests.rs`. Keep their intent: backups made, conflicts warned, a running game refused, unsaved edits handled. Express them through Copy. Delete only tests whose subject no longer exists (pull-all-accounts).
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: Copy settings to accounts replaces Pull and Push"`

### Task 6: Accounts home and Settings

**Files:**
- Move: `crates/bankstander/src/ui/sync/` → `crates/bankstander/src/ui/accounts/` (`git mv`; rename `SyncScreen` → `AccountsScreen` and `Screen::Sync` → `Screen::Accounts`)
- Create: `crates/bankstander/src/ui/settings.rs`
- Modify: `app.rs` (`Screen`, `Screen::ALL`, `screen_bar` gear, `layout`, `back_fallback`), `ui/bank/mod.rs:32` and `ui/ground.rs:24` (`NO_SESSION`), the Swaps empty state (`app.rs:634`), `crates/osrs-sync/src/accounts.rs` (`display_names` ~164) or `Accounts::label` (mod.rs ~203)
- Test: every `app_*_tests.rs` that queries "Sync", `Screen::Sync`, "Game folder", "Copy in current/" or "u0"/"u10" labels; new `app_accounts_home_tests.rs`

**Interfaces:**
- Produces: `pub struct SettingsScreen` with `pub fn ui(&mut self, ui, accounts: &mut AccountsScreen, items: ItemsInfo) -> Outcome`. It draws these sections, moved as functions out of the old Sync `ui()`:
  - Item list, fonts and menus;
  - Display;
  - Keep backups;
  - Results;
  - (desktop) "Backups folder" chooser and "Open folder…";
  - the build label and Licences.

  The Results log and job state stay owned by `AccountsScreen`. Settings borrows it.
- Produces: `Screen::{Accounts, Swaps, Bank, Ground, Settings}`. `Screen::ALL` holds the four tabs labelled "Accounts", "Swaps", "Bank", "Ground items". The gear "⚙" has the accessible name "Settings".
- Produces: `Place` labels "Personal", "Work" and "PC", used by every account label. Labels read "{name} · Personal", "{name} 6789 · Personal" on a clash, and "… 5555 · Personal" without a name.

**Behaviour (spec "Accounts", sketch included):**
- **Order.** Accounts is the first screen. The no-root note and "Check again" come at the top. Then one card per listed account, the phone's u0 and u10 together. Then "Removed accounts (n)", folded.
- **Card.** A `widgets::panel`-style frame containing:
  - the name in a heading;
  - the place label, muted;
  - "editing" on the open account's card, with a gold edge;
  - a status line when relevant: "Game running: close it to save", "Files unreadable", "Missing {file}". These come from the existing `status`/`Accounts.problems` data, which replaces the "Game files" list. That list and its section are deleted.
  - Tapping the card opens that account live: `request_open(SaveTarget::Game(a))`, then a switch to the Swaps screen. A backups-only account's card isn't tappable and shows "Backups only".
- **The ⋯ menu.** A ⋯ button on each card opens the Choose Option menu (`widgets::choose_option`, the existing popup) with "Copy settings to accounts…", "Backups…", "Remove from list…" and "Delete…" (the last in danger ink). The accessible name of the ⋯ button is "More for {label}". The four row buttons and the red Delete row go, and Task 5's "Copy settings…" button goes too.
- **Removed.** "Open for editing", "Nothing open.", `PER_ACCOUNT` and the opened-session summary are removed. The session bar now shows these.
- **Empty states.**
  - Swaps, Bank and Ground with no session show "No account open" and a "Choose account" button that switches to Accounts.
  - No accounts found: "No accounts found yet: log in to the game once, then Refresh." plus Refresh, which is kept.
- **Back.** It goes to Accounts from any screen. From Settings it goes to Accounts, and from Accounts the app is sent to the background.
- **Remove dialog.** `REMOVE_HIDDEN` loses its mention of Pull and Push. New copy: "It's hidden here and skipped when copying settings."

- [ ] **Step 1: Write the failing tests** (`app_accounts_home_tests.rs`):
  - `cards_open_live`: tap Test Alt's card. The screen is Swaps, the session source is `Game(Test Alt)`, and the chip reads "Test Alt · Work".
  - `more_menu_has_the_four_actions`.
  - `settings_holds_app_sections`: the gear goes to Settings, which has "Keep backups", "Display", "Item list, fonts and menus" and "Licences". Accounts has none of them.
  - `no_copy_or_profile_jargon_visible`: on Accounts, Settings and a card's ⋯ menu, no visible label contains "current/", "Game folder", "Copy in current", "u0" or "u10".
  - `empty_states_offer_choose_account`.
  - `back_from_settings_goes_to_accounts`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Move the code first, without changing it, and commit that move separately (`git commit -m "Editor: ui/sync becomes ui/accounts (move only)"`). Then make the behaviour changes. Update all affected tests. The code map's section 8 lists them.
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: Accounts home with account cards; Settings screen"`

### Task 7: Live start-up and game changes

**Files:**
- Modify: `crates/bankstander/src/app.rs` (`impl eframe::App::save` ~408, `App::new` ~164, `frame_ui`), `ui/accounts/mod.rs` (`AccountsScreen::new`, `poll_job` `Job::Status` arm, `save_now`), `crates/bankstander/src/android.rs` only if the focus event doesn't arrive (see ruling)
- Test: `app_accounts_home_tests.rs`, `app_session_bar_tests.rs`, `app_drafts_tests.rs`

**Interfaces:**
- Consumes: `Session::{changed_on_disk, reload_kinds, changes_by_area}` (Task 2), `Toasts` (Task 3).
- Produces:
  - `const LAST_ACCOUNT_KEY: &str = "last_account"`. eframe storage holds `AccountId::key()` of the last account opened live, written in `App::save`.
  - On Android, where eframe storage may not persist, it is a file `last_account.txt` beside the drafts dir instead. Pick whichever the app already persists `sync_dir`-like state with on Android, and say which.
  - `AccountsScreen::new(.., last_account: Option<AccountId>)` and `pub fn set_last_account_for_test`.
- Produces: `AccountsScreen::check_disk(&mut self, ctx, ws: &mut Option<Workspace>, before_save: bool)`. It runs `changed_on_disk` in a job, then:
  - kinds with no edits are reloaded with `reload_kinds`, and a toast says so: "Reloaded {area labels}: the game changed them";
  - kinds with edits:
    - if `before_save`: the conflict dialog;
    - else: nothing yet. The check runs again at Save.

**Behaviour (spec "Start-up", "Game files that change while an account is open", "Root on Android"):**
- **Start-up.**
  - After the draft question and the first account read (`Job::Status` arm), if no session is open, root is OK and `last_account` is among the listed, non-removed accounts, open it live.
  - Otherwise nothing opens. If the last account is gone, the Accounts screen shows one muted line: "{label} is no longer here, so nothing was opened."
  - Desktop `start_dir` still wins.
- **Remembering.** Opening an account live sets `last_account`.
- **Coming back.** When the app is focused again (ruling above), run `check_disk(before_save: false)`.
- **Before every Save.** `save_now` first runs `check_disk(before_save: true)`. The save proceeds only when no conflict remains.
- **The conflict dialog.** Title "The game changed {file} since you opened it", one dialog per conflicting kind, listing the affected areas.
  - "Keep my edits" (primary): save over it, with the usual backup.
  - "Use the game's" (danger): `reload_kinds([kind])`, which drops those edits.
  - Cancel: no save.

- [ ] **Step 1: Write the failing tests.**
  - `reopens_last_account_at_start`: `set_last_account_for_test(Test Alt)`, then start. Test Alt's game is open, with no tap.
  - `last_account_gone_opens_nothing`.
  - `no_root_opens_nothing`.
  - `focus_regain_reloads_unedited_file`: open, write new prefs bytes to MemFs, send a focus-lost then focus-gained frame (`egui::RawInput` `viewports` focused flag, or `Event::WindowFocused`). The session's prefs now equal the new bytes, and the toast starts "Reloaded".
  - `save_conflict_offers_keep_or_use_game`: edit bank tags, change prefs on disk, then Save. The dialog appears. "Use the game's" drops the edit and writes nothing. "Keep my edits" writes and makes a backup.
  - `restored_draft_wins_over_last_account`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: reopen the last account live; reload or ask when the game changed files"`

### Task 8: Swap lines with context; one vocabulary

**Files:**
- Modify: `crates/bankstander/src/ui/swaps.rs` (`CATEGORIES` ~80, `TABS` ~89, `KINDS` ~93, line rendering ~780-860, help line ~299)
- Test: `app_swaps_tests.rs`, `app_ui_tests.rs`, `app_layout_tests.rs`

**Interfaces:**
- Produces: `fn context_label(c: Category, kind: Option<OptionsKind>) -> &'static str`, returning "Bank · Withdraw", "Bank · Deposit", "Shop · Buy", "Shop · Sell", "Worn", "NPC/object" or "Item". Use what the line's data allows. If the line can't tell Buy from Sell, show "Shop".
- Produces: `CATEGORIES` with the filters All · Item · Worn · Withdraw · Deposit · Buy · Sell · NPC/object, and `KINDS` with the tabs in the same words and order: Item, Worn, Withdraw, Deposit, Buy, Sell. The New swap form's "Item/NPC" becomes "Item" and "NPC/object" becomes a tab.
  - **If the data can't support a filter** (Buy vs Sell, or Worn), keep the closest existing filter and report the gap.
- Produces: `TABS` reading "Swaps" and "Shift-click swaps".

**Behaviour:**
- **Each line.** The muted context label goes after the name. Edit becomes a trailing "✎" with the accessible name "Edit {name}", on the name row, and the separate Edit row is removed.
- **Help line.** "{shown} of {total} lines. Tap an option to move it to the bottom, drag to reorder; hold or right-click for more." "Deprioritise" becomes "Move to bottom" in the help line, the menu entries and the accessible names.

- [ ] **Step 1: Write the failing tests.**
  - `lines_show_context`: a deposit line shows "Bank · Deposit" next to its name.
  - `filters_and_new_swap_share_words`: the filter labels, excluding All, equal the New swap tab labels.
  - `edit_is_inline_pencil`: no button with the bare label "Edit", and "Edit {name}" exists on the name row (same y-band).
  - `move_to_bottom_wording`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Update the tests that queried "Alt swaps", "Edit {name}" positions and "deprioritise".
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: swap lines say where they apply; one vocabulary for filters and New swap"`

### Task 9: Drafts name their account; wording sweep; APK

**Files:**
- Modify: `ui/accounts/mod.rs` (`draft_title` ~793, `describe` ~730), `ui/accounts/dialogs.rs` (`draft_dialog` ~456), `drafts.rs` only if needed, any remaining visible strings
- Test: `app_drafts_tests.rs`; a new sweep test

**Behaviour:**
- **Drafts.** `draft_title` and `describe` name the account only: "Test Main · Personal". There is no "game folder"/"copy". A Folder source keeps its path.
- **Old drafts.** Old drafts of `current/` copies still load as Folder sources. If the account still exists, the start-up question offers Restore into that account's game (the session opens `Game(a)` and the edits are applied). If it's gone, it offers discard only, as the spec says. The Gone line keeps its wording.
- **Sweep.** Grep every user-visible string in `crates/bankstander/src` (labels, `muted`, `RichText`, Confirm titles and lines, toasts) for "current/", "copy in", "game folder", "Pull", "Push", "u0", "u10", "Sync screen" and "Alt swaps", and fix each to the spec's wording.

- [ ] **Step 1: Write the failing tests.**
  - `draft_question_names_the_account`: the title is "Restore unsaved edits to Test Main · Personal from …?".
  - `old_copy_draft_restores_into_the_game`.
  - `visible_text_has_no_old_words`: walk every screen (Accounts, Swaps, Bank, Ground, Settings, a card's ⋯ menu, the Copy dialog, Backups…) at phone size and assert that no accesskit node's label or value contains any old word (case-sensitive "Pull", "Push", "current/", "u0", "u10", "Game folder", "Alt swaps", "Sync screen").
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace` and `cargo apk check -p bankstander-android` (in the README's build environment). Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: drafts name their account; last of the old wording"`
- [ ] **Step 6: Build the APK.** The controller builds it with `cargo apk build -p bankstander-android --release`, after the commit.
