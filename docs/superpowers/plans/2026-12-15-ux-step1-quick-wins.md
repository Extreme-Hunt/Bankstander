# UX step 1: quick wins — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship step 1 of the UX overhaul: the small, standalone fixes to saving, keys, errors, hints, accessibility and touch sizes.

**Architecture:** Changes stay inside `crates/bankstander`, in the existing modules: `ui/widgets.rs` gains two small helpers, the Sync view's `Confirm` gains two flags, and `App` handles the desktop shortcuts. No new modules. Step 2 later replaces the Sync screen, so nothing here moves Sync sections around.

**Tech Stack:** Rust 1.100.1 (GNU toolchain on Windows), egui/eframe 0.35, egui_kittest for UI tests.

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md`, section "Step 1: quick wins".

## Global Constraints

- **Tests.** Every task keeps `cargo test -p bankstander` green (and `cargo test --workspace` at the end). UI checks run only through the egui_kittest harness: never launch the app, and never use OS-level input.
- **Commits.** No attribution, Co-Authored-By or Claude-Session lines in commit messages.
- **Data.** Never commit Jagex data (item sprites, fonts, cache files). Test fixtures stay the generic "Test Main" / "Test Alt" ones.
- **Accessible names.** The existing tests query widgets by role and label (`get_by_role_and_label`, `get_by_label`). Changing a widget's accessible name means updating every test that queries the old name in the same task.
- **Exact copy.** Copy fixed by this plan is used verbatim. All user-visible text keeps the house style: sentence case, plain words, no "please".

## Rulings on the spec

- **Escape.** "Escape closes the innermost open mode" moves to step 3, where the modes it closes are defined. Today egui already closes dialogs and popups on Escape. Mapping Escape to the Back fallback now would make Escape on desktop jump to the Sync screen.
- **Push error.** "Errors beside their cause" covers the bank "New tag" error only. The Sync example (the "No accounts were found to push to" error from `open_push`) belongs to Push, which step 2 removes. Moving it now would be thrown away.

## Review Focus

1. **Save after edits are reverted by hand.** If an edit is reverted by hand so the bytes equal the loaded file, Save is disabled again (`Session::dirty()` compares against the baseline). Pinned by a test in Task 1.
2. **Ctrl+S while a dialog is open.** It does nothing, and never stacks a second confirm. Pinned in Task 2.
3. **Ctrl+S while a job runs.** It does nothing, the same as the disabled Save button. Pinned in Task 2.
4. **Enter in a danger dialog.** Enter cancels and never discards or deletes, because Cancel is the default there. Pinned in Task 1 for Discard and Delete tag.
5. **Exact chip names.** Old tests that click chips by their bare option name still find them. The new names start with the option text, and tests are updated to the exact new names. Pinned in Task 4.

---

### Task 1: Save and Discard states

**Files:**
- Modify: `crates/bankstander/src/ui/widgets.rs` (near `confirm_choice`, ~719)
- Modify: `crates/bankstander/src/ui/sync/mod.rs` (`struct Confirm` ~311, Save/Discard buttons ~1804-1810, `discard_confirm` ~1336, `save_confirm` ~1347, "Discard and open" ~924; every `Confirm { … }` literal)
- Modify: `crates/bankstander/src/ui/sync/dialogs.rs` (`confirm_dialog` ~422)
- Modify: `crates/bankstander/src/ui/bank/mod.rs` (`confirm_pending` ~429)
- Test: `crates/bankstander/src/app_ui_tests.rs`, `crates/bankstander/src/app_bank_tests.rs`

**Interfaces:**
- Produces: `pub fn confirm_choice_with(ctx: &egui::Context, title: &str, lines: &[String], actions: &[&str], can_confirm: bool, danger: bool) -> Option<Option<usize>>` in `widgets.rs`. `confirm_choice` becomes a call to it with `(true, false)`.
- Produces: the `Confirm` struct in `ui/sync/mod.rs` gains `can_confirm: bool` and `danger: bool`.

- [ ] **Step 1: Write the failing tests** (in `app_ui_tests.rs`, using the existing `harness`/`to_swaps` helpers)
  - `save_disabled_without_changes`: open the fixtures, go to Sync. The button with role Button and label "Save" is disabled (`!node.is_enabled()` / `accesskit` disabled). Make one swaps edit (as `secondary_click_on_line_opens_menu_and_deletes_it` does), and Save is enabled. Revert the edit by hand so the bytes match again (for example, drag a chip one place and back, without Discard). `dirty(&h).is_empty()` holds, and Save is disabled again.
  - `cant_save_disables_the_save_button`: make an edit that can't be encoded (type an option containing a comma, as the existing encode-error tests do). Press Save. The dialog lists a line starting "Can't save:" and its "Save" button is disabled.
  - `discard_is_a_danger_dialog`: with one edit, press Discard. The dialog's Cancel is focused, and pressing Enter leaves `dirty(&h)` non-empty.
  - (in `app_bank_tests.rs`) `delete_tag_enter_cancels`: open Delete on a tag. Enter leaves the tag count unchanged.
- [ ] **Step 2: Run them and confirm they fail.** Run `cargo test -p bankstander save_disabled_without_changes cant_save_disables discard_is_a_danger delete_tag_enter_cancels`. Expected: 4 FAIL.
- [ ] **Step 3: Implement.**
  - **`confirm_choice_with`:** add it as the Interfaces block gives it. It passes `can_confirm` and `danger` to `dialog_choice`.
  - **`Confirm` flags:** add `can_confirm` and `danger` to `Confirm`. Every existing literal gets `can_confirm: true, danger: false`, except:
    - Discard: `danger: true`.
    - "Discard and open": `danger: true`.
    - `save_confirm`: `can_confirm: s.encode().is_ok()`.
  - **Rendering:** `confirm_dialog` renders the confirm through `confirm_choice_with`.
  - **Save button:** `primary_if(ui, idle && !dirty.is_empty(), "Save")`.
  - **Bank Delete tag:** the bank's `confirm_pending` uses `widgets::danger_dialog(ctx, "bank-delete-tag", &title, "Delete", true, |ui| …)`, with the same two lines as labels.
- [ ] **Step 4: Run the tests.** Run `cargo test -p bankstander`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: Save only with changes; Can't save and Discard as safe dialogs"`

### Task 2: Desktop keyboard shortcuts

**Files:**
- Modify: `crates/bankstander/src/app.rs` (the frame loop near `begin_back`, ~470; `Screen::ALL` ~49)
- Modify: `crates/bankstander/src/ui/sync/mod.rs` (a new method beside `save_confirm`)
- Modify: `crates/bankstander/src/ui/swaps.rs` (search field ~284)
- Modify: `crates/bankstander/src/ui/ground.rs` (search field ~101)
- Test: `crates/bankstander/src/app_ui_tests.rs`

**Interfaces:**
- Consumes: `Confirm` with `can_confirm` (from Task 1).
- Produces: `pub(crate) fn request_save(&mut self, ws: &Option<Workspace>)` on the Sync view. It opens `save_confirm` only when `!self.busy()`, no confirm or dialog is open, and the session has changes. Otherwise it does nothing.
- Produces: a `focus_search: bool` field on the Swaps and Ground views. `App` sets it, and the view's search field calls `request_focus()` once and clears it.

- [ ] **Step 1: Write the failing tests** (in `app_ui_tests.rs`, `h.key_press_modifiers(egui::Modifiers::COMMAND, …)` as in `app_bank_tests.rs:533`)
  - `ctrl_s_opens_the_save_confirm`: with one edit on the Swaps screen, Ctrl+S shows a dialog titled as `save_confirm`'s title, and the screen stays Swaps.
  - `ctrl_s_does_nothing_without_changes_or_in_a_dialog`: with no edits, Ctrl+S opens nothing. With the save confirm open, a second Ctrl+S leaves exactly one dialog.
  - `ctrl_s_does_nothing_while_busy`: while a job runs (use the `Gate` from `test_support` as `back_ignored_while_busy` does), Ctrl+S opens nothing.
  - `ctrl_digits_switch_screens`: Ctrl+1/2/3/4 set `app(&h).screen` to Sync/Swaps/Bank/Ground.
  - `ctrl_f_focuses_search`: on Swaps, Ctrl+F gives the "Search swaps" field keyboard focus (`h.get_by_label("Search swaps")` is focused). On Ground, Ctrl+F focuses "Search hidden items". On Bank and Sync, Ctrl+F changes nothing.
- [ ] **Step 2: Run them and confirm they fail.** Run `cargo test -p bankstander ctrl_`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - **Where the keys are read:** in `App`, before the screens draw, consume `COMMAND+S`, `COMMAND+F` and `COMMAND+Num1..Num4` with `ctx.input_mut(|i| i.consume_key(…))`.
  - **Screens:** `Num1..Num4` map to `Screen::ALL[0..4]`. Switching screens is refused while a modal is open (`ctx.memory(|m| m.top_modal_layer().is_some())`).
  - **Ctrl+S:** calls `self.sync.request_save(&self.ws)`. The confirm it opens shows on any screen, as today's confirms do.
  - **Platforms:** the shortcuts are compiled on every platform. They are harmless on Android, where there is no hardware keyboard.
- [ ] **Step 4: Run the tests.** Run `cargo test -p bankstander`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: Ctrl+S, Ctrl+F and Ctrl+1..4 on desktop"`

### Task 3: Errors, hints and panels where the user is looking

**Files:**
- Modify: `crates/bankstander/src/ui/bank/grid.rs` (~107: the error under the tag header)
- Modify: `crates/bankstander/src/ui/bank/side.rs` (~110-128: the New tag panel)
- Modify: `crates/bankstander/src/ui/bank/mod.rs` (the screen's hint line)
- Modify: `crates/bankstander/src/ui/ground.rs` (~110 hint)
- Modify: `crates/bankstander/src/ui/swaps.rs` (the "+ New swap" button in the action bar; the New swap panel ~257)
- Modify: `crates/bankstander/src/add_dialog.rs` (~222, ~246 "Clear"); `crates/bankstander/src/ui/picker.rs` (beside `LIMIT`)
- Test: `crates/bankstander/src/app_bank_tests.rs`, `app_ground_tests.rs`, `app_swaps_tests.rs`, `app_add_tests.rs`

**Interfaces:**
- Produces: `pub const LIMIT_NOTE: &str = "Showing the first 50 matches. Type more to narrow them down.";` in `ui/picker.rs`. The `50` must equal `LIMIT`; a unit test asserts `LIMIT_NOTE.contains(&LIMIT.to_string())`.

- [ ] **Step 1: Write the failing tests.**
  - `new_tag_error_shows_in_the_panel` (bank): open New tag, leave the name empty, and tap an item. The text "Type a name for the new tag first." is inside the side panel's rect, not the grid's.
  - `bank_hint_line` (bank): the Bank screen shows exactly "Tap an item for its bank swaps; hold or right-click a tag or item for more."
  - `ground_hint_drops_more` (ground): the hint ends "Hold or right-click a name to remove it." and doesn't contain "for more".
  - `new_swap_panel_scrolls_into_view_and_hides_its_button` (swaps): at the phone size, scroll the list down, then press "+ New swap". The panel's first field is inside the scroll area's visible rect, and no button labelled "+ New swap" exists while the panel is open. It is back after the panel closes.
  - `add_dialog_clear_search_and_limit_note` (add): the add dialog's button is labelled "Clear search". A query matching more than 50 items (a short common query on the test item list, for example "a") shows `LIMIT_NOTE`, and a narrow query doesn't.
- [ ] **Step 2: Run them and confirm they fail.** Expected: FAIL.
- [ ] **Step 3: Implement.**
  - **New tag error:** the bank error is drawn in the New tag panel when `side` is New tag, and in the grid header otherwise. It is never drawn in both.
  - **Hints:**
    - The bank hint uses `widgets::muted` under the tag header.
    - Ground's hint text becomes `"{summary}. Hold or right-click a name to remove it."`.
  - **New swap panel:**
    - On the frame it opens, the panel calls `ui.scroll_to_rect(panel_rect, Some(Align::TOP))` once.
    - The action bar leaves out "+ New swap" while `new_swap.open`.
  - **Add dialog:**
    - Rename the "Clear" button to "Clear search" (both the label and the `button_row_height` labels).
    - Show `LIMIT_NOTE` (muted) under the result list when the list has `LIMIT` rows. This applies in the add dialog, in Ground's add list and in the New swap name suggestions.
- [ ] **Step 4: Run the tests.** Run `cargo test -p bankstander`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: errors and hints where the user is looking; New swap panel in view"`

### Task 4: Accessible names and focus rings

**Files:**
- Modify: `crates/bankstander/src/ui/widgets.rs` (`chip` ~214, `any_button`, `tick_row`, `segmented` ~547, `collapsible` ~639)
- Modify: `crates/bankstander/src/ui/ground.rs` (~216), `crates/bankstander/src/ui/swaps.rs` (~789, ~853)
- Modify: tests that query chips or these buttons by their old names
- Test: `crates/bankstander/src/app_swaps_tests.rs`, `app_ground_tests.rs`, unit tests in `widgets.rs`

**Interfaces:**
- Produces: `pub(crate) fn focus_ring(ui: &Ui, resp: &Response) -> bool` in `widgets.rs`. It paints a 2 px `theme::GOLD` stroke, outside `resp.rect` and at `theme::RADIUS`, when `resp.has_focus()`, and returns whether it painted.
- Produces: `pub(crate) fn chip_name(text: &str, kind: ChipKind) -> String`, with these values:
  - `Normal` → `text`
  - `LeftClick` → `"{text}, left-click"`
  - `Deprioritised` → `"{text}, moved to the bottom"`

- [ ] **Step 1: Write the failing tests.**
  - **`chip_name` (unit):** `chip_name("Deposit-All", ChipKind::LeftClick) == "Deposit-All, left-click"` and `chip_name("Trade", ChipKind::Deprioritised) == "Trade, moved to the bottom"`.
  - **`focus_ring_draws_only_when_focused` (unit, `egui_kittest::Harness`):** a `button` after `request_focus()` gives `focus_ring` → true; without focus → false.
  - **`repeated_buttons_are_named`:**
    - **Ground:** the Remove button of "Bucket" has the accessible name "Remove Bucket".
    - **Swaps:** each line's Edit button is "Edit <line name>", and in edit mode Delete line is "Delete line <line name>".
- [ ] **Step 2: Run them and confirm they fail.** Expected: FAIL.
- [ ] **Step 3: Implement.**
  - **Chips:** `chip`'s `widget_info` label becomes `chip_name(text, kind)`.
  - **Named buttons:** the Ground Remove and the Swaps Edit and Delete line buttons use `widgets::button_named(ui, "<visible>", &format!("<visible> {name}"))`.
  - **Focus rings:** call `focus_ring` from `any_button`, `chip`, `tick_row`, each segment of `segmented`, and the header of `collapsible`.
  - **Old names:** update every test that queries a chip by its bare name to the new names (`grep -rn "get_by_label\|query_by_label" crates/bankstander/src/*tests*.rs`).
- [ ] **Step 4: Run the tests.** Run `cargo test -p bankstander`. Expected: all pass.
- [ ] **Step 5: Commit.** `git commit -am "Editor: named repeated buttons, chip states in their names, focus rings"`

### Task 5: Touch targets, then the APK

**Files:**
- Modify: `crates/bankstander/src/ui/theme.rs:72` (`TOUCH`)
- Modify: `crates/bankstander/src/text_input.rs` (~567 and ~581: `min_size(egui::vec2(…, 32.0))`)
- Test: unit tests in `text_input.rs`; `app_layout_tests.rs` (existing overflow checks)

**Interfaces:**
- Consumes: `widgets::min_touch()` (48 on Android after this task, 28 on desktop).

- [ ] **Step 1: Write the failing test.** `text_field_is_at_least_touch_height` (unit, kittest): a `text_input::field` has `rect.height() >= widgets::min_touch()`. Fails on desktop only if `min_touch()` > 32, so also assert `theme::TOUCH == 48.0` in `touch_is_48`.
- [ ] **Step 2: Run it and confirm it fails.** Expected: `touch_is_48` FAIL.
- [ ] **Step 3: Implement.** `TOUCH = 48.0`. Both text-field `min_size` heights become `widgets::min_touch().max(32.0)`.
- [ ] **Step 4: Run the tests.** Run `cargo test --workspace`. Expected: all pass, including the phone-size overflow checks in `app_layout_tests.rs`. Those run with desktop `min_touch()`, so the 48 dp size itself is checked on the phone with the APK from step 6.
- [ ] **Step 5: Commit.** `git commit -am "Editor: 48 dp touch targets; text fields at touch height"`
- [ ] **Step 6: Build the APK.** Build it after committing, with the usual environment (`ANDROID_HOME`, `ANDROID_NDK_ROOT` ndk 26.3.11579264, `JAVA_HOME` jdk-17, `CARGO_APK_RELEASE_KEYSTORE`, and the password read from its file and never printed). Run `cargo apk build -p bankstander-android --lib --release`. Expected: `target/release/apk/bankstander.apk` is written.
