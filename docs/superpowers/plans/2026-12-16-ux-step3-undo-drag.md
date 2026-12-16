# UX step 3: undo and hold-to-drag — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every edit can be undone; removing things stops asking first; on touch, lists scroll instead of moving things by accident; Back closes the innermost mode first.

**Architecture:** The undo stack lives in `Session`, filled at the three write points with a snapshot of the one file an edit changes. The app watches the session for a "snack" (a remove/reorder edit) and shows an Undo toast. Hold-to-drag is one gesture helper in `widgets` that every draggable uses. Each view gets `fn back(&mut self) -> bool`.

**Tech Stack:** Rust, egui/eframe 0.35, egui_kittest. Android via cargo-apk.

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md` — "Step 3: undo and hold-to-drag", "The change count and undo (step 3 preparation)", "Testing".

## Global Constraints

- `cargo test --workspace` green, no warnings; `cargo apk check -p bankstander-android` clean when Android code is touched. UI checks only via egui_kittest; never launch the GUI app; never OS-level input.
- Safety: no game write without a backup first; nothing writes while the game runs; never silently overwrite a game change to an edited file; never create users/<id>. Undo never writes a file — it only changes the open session.
- Undo stack: one per session, at most **50** snapshots; cleared on open, save, discard and reload.
- Snackbar: **5 s**, text `Removed "Bucket"` style, action **Undo**; shown after Delete line, Remove option, Remove item, Delete tag, Remove hidden name, chip move to bottom, and drag moves.
- Undo button in the session bar on every screen that shows the bar; desktop **Ctrl+Z** undo, **Ctrl+Shift+Z** redo.
- Confirms that go: Delete tag, Remove from list. Confirms that stay: Copy settings, Restore, Delete, Discard.
- Touch drag starts only after a **250 ms** hold without moving beyond the touch slop; a move before that scrolls. A **500 ms** still hold opens the Choose Option menu, as today. Mouse drags start immediately.
- Chip tap in the swaps list opens that line's editor (no longer moves to bottom).
- Back and Escape close the innermost mode first; a tap on the backdrop no longer closes a dialog that holds choices.
- Step 1 accessibility rules hold: distinct accessible names, 48 dp touch targets on the phone, focus rings.
- No attribution lines in commits.

## Review Focus

1. Undo after a save, reload, discard or account switch must do nothing (stack cleared) — never resurrect pre-save content into a fresh session.
2. Undo to baseline disables Save and drops the draft; the "has unsaved edits" questions (open another, Copy target, Restore, Remove) agree with the bar's count.
3. A finger flick that starts on a bank item, chip or handle scrolls and moves nothing; a 250 ms hold then a move drags; a 500 ms still hold opens the menu and drags nothing.
4. Back on the phone with the swaps editor open closes the editor and stays on Swaps; a second Back goes to Accounts.
5. A tap outside the Copy settings dialog keeps the ticked targets.

---

### Task 1: One notion of "unsaved"; the undo stack in Session

**Files:** Modify `crates/bankstander/src/session.rs`, callers of `dirty()` (accounts, drafts, app), the three write points (`ui/swaps.rs` `apply_edit`, `ui/bank/mod.rs` `BankView::commit`, `ui/ground.rs` `GroundView::commit`). Test: unit tests in `session.rs`; `app_session_bar_tests.rs`.

**Interfaces:**
- Produces: `Session::dirty()` is baseline-aware: the kinds whose current encoding differs from baseline (cache the result per `revision`). Every "has unsaved edits" check and the disk-check partition now agree with `changes()`.
- Produces: `pub struct Snack { pub text: String }`; `Session::push_undo(&mut self, kind: FileKind, area: Area, snack: Option<String>)` — called by a write point *before* it mutates, it stores the model of `kind` (and the `counts` map) as it is now. `Session::undo(&mut self) -> Option<FileKind>` and `Session::redo(&mut self) -> Option<FileKind>` restore the stored model and counts, push the current state to the other stack, bump `revision` (drafts refresh) and return the kind changed. `can_undo()`, `can_redo()`, `take_snack() -> Option<Snack>`.
- A new edit clears the redo stack. Both stacks are emptied by `load`, `discard`, `reload_kinds`, `adopt_saved`. At most 50 undo entries (drop the oldest).
- Fix the step 2 deferred minor: `adopt_saved`'s recount labels a still-dirty prefs file by the areas that actually differ (bank tags vs ground items), not always Bank tags.

- [ ] **Step 1: Write the failing tests.** `edit_then_revert_by_hand_is_not_dirty` (dirty() empty, changes() 0); `undo_restores_the_file_and_count`; `undo_each_write_point` (one edit each in swaps, shift-click swaps, bank, ground → undo restores that file's bytes); `redo_after_undo`; `new_edit_clears_redo`; `undo_stack_caps_at_50`; `save_discard_reload_clear_undo`; `undo_to_baseline_disables_save` (UI: Save disabled, pill gone); `open_another_after_hand_revert_asks_nothing`; `remove_snack_is_offered` (a Delete line edit yields a snack `Removed "{line name}"`; an Add does not).
- [ ] **Step 2: Run them; confirm they fail.**
- [ ] **Step 3: Implement.** Each write point calls `push_undo` with its kind, area and, for remove/reorder edits, the snack text: Delete line / Remove option → `Removed "{name}"`; chip move to bottom → `Moved "{option}" to the bottom`; drag → `Moved "{thing}"`; Remove item → `Removed "{item}"`; Delete tag → `Deleted tag "{tag}"`; Remove hidden name → `Removed "{name}"`.
- [ ] **Step 4: `cargo test --workspace`.** All pass.
- [ ] **Step 5: Commit.** `Editor: one notion of unsaved; undo stack in the session`

### Task 2: Undo in the UI; the confirms that go

**Files:** `ui/session_bar.rs`, `app.rs` (`shortcuts`, `toast_action`, after-layout snack check, per-kind view refresh), `ui/bank/mod.rs` (`confirm_pending` Delete tag), `ui/accounts/mod.rs` (`ask_remove`). Tests: `app_session_bar_tests.rs`, `app_bank_tests.rs`, `app_accounts_tests.rs`, `app_ui_tests.rs`.

**Interfaces:**
- Consumes: Task 1's `undo/redo/can_undo/can_redo/take_snack`.
- Produces: `ToastAction::Undo` and `ToastAction::PutBack(AccountId)` (restore a removed account to the list); `Toast` gets a per-toast duration (`Toast::lasts: f32`, default 4 s, snack 5 s).
- Session bar: an **Undo** button ("↶", accessible name "Undo") beside the change pill, shown when `can_undo()`. Desktop Ctrl+Z / Ctrl+Shift+Z in `App::shortcuts` (skipped while a modal is open or a text field has focus).
- After undo/redo, refresh only the views of the kind that changed (reuse the per-kind reset from the step 2 final fix wave), keeping the screen and open panels where they still make sense.
- Delete tag deletes at once with the snack. Remove from list removes at once with toast `Removed {label} from the list` and action Undo (`PutBack`); the "unsaved edits" refusal stays.
- Carried: the step 1 `focus_search` flag can linger when Ctrl+F lands on a screen without search — clear it when the screen changes.

- [ ] **Step 1: Write the failing tests.** `undo_button_undoes_across_screens` (edit in Bank, go to Swaps, Undo → bank edit gone); `ctrl_z_and_ctrl_shift_z`; `ctrl_z_ignored_in_text_field`; `snackbar_undo_restores_deleted_line` (Delete line → toast `Removed "…"` with Undo → line back); `snackbar_lasts_5_s`; `delete_tag_has_no_confirm` (rewrite `deleting_a_tag_asks_first` / `delete_tag_enter_cancels`); `remove_from_list_has_no_confirm_and_can_be_put_back`; `focus_search_cleared_on_screen_change`.
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: Undo button, Ctrl+Z and an Undo snackbar; deleting a tag and removing an account no longer ask`

### Task 3: Hold-to-drag on touch

**Files:** `ui/widgets.rs` (gesture helper next to `held_still`), `ui/bank/grid.rs` (`grid`, `strip`, `finish_drag`), `ui/swaps.rs` (`LineEditor::line` chips, `OptionList::show` handles), `ui/bank/side.rs` (swaps panel uses `LineEditor`). Tests: `widgets.rs` unit tests, `app_bank_tests.rs`, `app_swaps_tests.rs`.

**Interfaces:**
- Produces: `widgets::drag_gesture(ui: &Ui, resp: &Response) -> DragGesture` with `DragGesture::{None, Armed, Started, Dragging, Released}` (names may differ; one helper for every draggable). Touch: `Armed` after 250 ms still (`theme::DRAG_HOLD = 0.25`), `Started` on the first move beyond the slop after that; a move beyond the slop before 250 ms leaves the touch to the scroll area. A 500 ms still hold (`theme::LONG_PRESS`) opens the menu and disarms the drag. Mouse: `Started` on egui's `drag_started()`.
- Approach: draggables sense click only on touch until armed, so the enclosing `ScrollArea` gets the flick; when armed, take the drag over (e.g. `ctx.set_dragged_id`) — the implementer verifies in a kittest that the scroll offset moves on a flick and nothing reorders. Keep the existing "last seen position" handling for the touch release.
- Applies to: bank items and tags, swap chips (list and bank panel), edit-mode option rows and their handles, the New swap option list.

- [ ] **Step 1: Write the failing tests.** `flick_on_bank_item_scrolls_and_moves_nothing` (simulated `Event::Touch` + pointer events: scroll offset changes, prefs unchanged); `hold_250_then_move_drags_bank_item`; `hold_500_still_opens_menu_and_drags_nothing`; `flick_on_chip_scrolls`; `hold_then_drag_chip_reorders`; `flick_on_handle_scrolls`; `mouse_drag_starts_immediately` (existing mouse drag tests stay green).
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: on touch, hold to drag; a flick scrolls`

### Task 4: A chip tap opens the line's editor

**Files:** `ui/swaps.rs` (`LineEditor::line`, header hint), `ui/bank/side.rs` (hint), wording tests. Tests: `app_swaps_tests.rs`, `app_bank_tests.rs`, `app_wording_tests.rs`.

**Interfaces:**
- A chip tap in browse mode opens that line's in-list editor (`set_editing(Some(i))`), in the swaps list and the bank swaps panel alike. Moving an option to the bottom happens in the editor (its ↓/dash control) or the Choose Option menu ("Move to bottom {option}" stays).
- Hints: swaps header `"{shown} of {total} lines. Tap a line to edit it; hold or right-click for more."`; bank panel `"Tap a swap to edit it; hold to drag."`.

- [ ] **Step 1: Write the failing tests.** `chip_tap_opens_editor` (no edit made, the editor is open for that line); `bank_panel_chip_tap_opens_editor`; `move_to_bottom_still_in_menu`; hint wording tests updated.
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.** Update the tests that tapped a chip to move it (use the menu or the editor).
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: tapping a swap opens its editor`

### Task 5: Back closes the innermost mode; dialogs keep their choices; APK

**Files:** `app.rs` (`back_fallback`, `begin_back`, desktop Escape), `ui/swaps.rs`, `ui/bank/mod.rs`, `ui/bank/side.rs`, `ui/ground.rs` (`fn back`), `ui/widgets.rs` (`dialog_choice`/`modal` backdrop option), `ui/accounts/dialogs.rs` (Copy, Delete, Keep backups dialogs). Tests: `app_ui_tests.rs`, `app_accounts_tests.rs`, `app_bank_tests.rs`.

**Interfaces:**
- Produces: `fn back(&mut self) -> bool` on `SwapsView` (editor → New swap panel), `BankView` (tag rename → "+ New bank swap" chooser → side panel), `GroundView` (nothing beyond its modal; returns false). `back_fallback` asks the current screen's view first; only when it returns false does it go to Accounts / background as today.
- Desktop Escape (a real key press, not Back) closes the innermost mode the same way but never changes screen or sends the app to the background.
- Produces: a `widgets` dialog option `keep_on_backdrop` (name may differ): a backdrop tap does nothing; Escape/Back still cancel. Used by Copy settings, Delete (tick) and Keep backups (custom number).

- [ ] **Step 1: Write the failing tests.** `back_closes_editor_then_leaves`; `back_closes_new_swap_panel`; `back_closes_bank_rename_then_panel`; `escape_closes_editor_and_stays`; `backdrop_tap_keeps_copy_ticks`; `back_cancels_copy_dialog`.
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`; `cargo apk check -p bankstander-android`.**
- [ ] **Step 5: Commit.** `Editor: Back closes the innermost mode first; dialogs with choices ignore a stray tap`
- [ ] **Step 6: Build the APK** (controller): `cargo apk build -p bankstander-android --release`.
