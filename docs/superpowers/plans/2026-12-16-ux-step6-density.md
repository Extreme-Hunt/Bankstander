# UX step 6: match the mockups' density — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** On the phone the app looks like the review's mockups: compact pills, chips, buttons and option rows, one card per swap line, a line editor with its Delete in a ⋯ menu. Every hit area stays at least 48 dp. A hold on a bank item or swap chip that then moves always drags, and potted tree seedlings and saplings get slot labels like herbs.

**Architecture:** Step 1 made 48 dp the *painted* size of every control. This plan separates the painted box from the hit area. A shared helper allocates a slot grown to `min_touch()`, senses over the slot, and paints the compact visual centred in it. The touch sweep keeps measuring accessibility rects, which become the hit slots. A new test pins the painted sizes. The screens then adopt the mockup's layouts on top of this helper. Draggables get a menu that opens on release. `herb_labels.rs` gains a tree table.

**Tech Stack:** Rust, egui/eframe 0.35, egui_kittest (+ wgpu screenshot tests, ignored by default). Android via cargo-apk (NativeActivity; Java dialogs in `crates/bankstander/java`, untouched here).

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md`: step 1 (touch targets, accessible names), step 3 (hold-to-drag, hold timings), step 4 (tokens, type roles, three tab levels, herb labels). Rulings: `docs/superpowers/rulings/2026-12-16-ux-overhaul-rulings.md`. Mockups: `docs/superpowers/specs/references/2026-12-15-ux-review/mockups.html`, "Route B on the phone". Code map, with the mockup's measured sizes: `.superpowers/sdd/2026-12-16-ux-step6-density/context.md`.

## Decisions (for the rulings log)

1. **Painted size apart from hit size.**
   - `widgets::touch_slot` allocates a slot that is the visual grown to `min_touch()` in each axis. The response covers the slot, and the visual is painted centred in it.
   - Hand-placed controls (option-row cells, the name hit) use `widgets::touch_rect`. It grows the visual to `min_touch()` within a given room.
   - Slots are laid out side by side and never overlap. On the phone in this plan, no two targets come closer than 48 dp, so no hit area is split: every hit is at least 48 dp.
   - The touch sweep keeps measuring node rects, which are now the hit slots. A new test pins the painted sizes, and another checks that no two tap targets overlap.
2. **Swap list cards.**
   - One card per line.
   - Row 1 is a 48-dp band: the sprite, the name, the context, and an unboxed ✎ at the right end.
   - Below that, compact chips in 48-dp bands. The left-click chip is marked as today.
   - The separators between lines go, and the cards are SPACE_S apart. The bank panel's line list uses the same cards.
3. **Line editor.**
   - Option rows are painted 36 dp tall in 48-dp slots, with plain ≡ ↓ ✕ glyphs: no cell boxes and no dividers.
   - The note "The first is the left-click." sits above the rows.
   - "Available" is shown as compact chips, followed by a dashed "+ custom" chip.
   - "Delete line" moves into a ⋯ menu in the editor header. On the phone's page the header reads ← name · context ⋯. In a pane or the bank panel it reads name · context ⋯ Done.
4. **Swaps hint line.** The count "{n} of {m} lines" shows only while a search or a filter narrows the list. Otherwise there is no hint line, on every size class. The sub-tabs stay, narrowed to the text plus SPACE_M on each side.
5. **Menus on draggables open on release.** On touch, a hold on a draggable that has a menu still arms at 250 ms. The menu no longer opens while the finger is down. It opens on release if the press never moved past the touch slop and was held for at least `LONG_PRESS` (500 ms). So a hold that then moves always drags. A release before 500 ms is a tap, as today. Right-click on the desktop is unchanged.
   - This applies to the bank tag strip, bank items and swap chips.
   - Option-row handles and Add items rows have no menu, so they are unchanged.
   - Things that are not draggable keep the menu that opens while held: line names, ground rows and account cards.
6. **Potted plant labels.**
   - Every "{Tree} seedling", "{Tree} seedling (w)" and "{Tree} sapling" gets the tree's label at the slot's bottom-left, short or medium as for herbs.
   - The tree names are oak, willow, maple, yew, magic, redwood, teak, mahogany, camphor, ironwood, rosewood, apple, banana, orange, curry, pineapple, papaya, palm, dragonfruit, calquat, celastrus, spirit and crystal. All were verified in the app's item list.
   - A watered seedling's label is drawn in `theme::WATERED` blue, as grimy herbs use green. A sapling is told apart by its icon.
   - Quest saplings ("Auguste's sapling", "White tree sapling") and tree seeds get no label.
   - A Settings checkbox "Tree seedlings and saplings" turns them on or off. It is on by default and is saved as `plants=` in `display.txt`.
7. **Compact size tokens.** In `theme`: `CONTROL_S = 28` (chips, filter pills, the session bar's unsaved pill), `CONTROL_M = 32` (the boxed icon buttons ← ↶ ⋯), `CONTROL_L = 36` (text buttons, option rows).
   - Painted height = `max(text + 2·SPACE_XS, min(token, min_touch()))`. On the desktop (`min_touch()` 28), every size stays as it is today.
   - `action_button` keeps its full touch height: it is the thumb's main action, and the mockup draws it larger too.
8. **Session bar.** It stays one 48-dp row. The account becomes unboxed text with "⏷" (it has a hover fill and a focus ring). The unsaved pill is painted 28 dp tall. Save and Undo get the compact button sizes.

## Global Constraints

- **Order:** this plan runs after `docs/superpowers/plans/2026-12-16-review-fixes.md`, which edits `session.rs`, `ui/accounts/mod.rs`, `osrs-formats`, `osrs-sync`, and also `ui/swaps.rs` (`apply_edit`), `ui/bank/mod.rs`, `ui/ground.rs`, `ui/settings.rs`, `app.rs` and `app_session_bar_tests.rs`. Re-grep the code map's names before editing. Do not edit `session.rs`, `ui/accounts/mod.rs`, `osrs-formats` or `osrs-sync`: the account card's ⋯ changes only through `widgets::more_button`.
- **Size spec (phone, in dp = egui points at `min_touch()` 48):**
  - The hit slot of every tappable control is ≥ 48 × 48. `action_button`s are painted the full 48.
  - Painted sizes:
    - Chips: `CONTROL_S` 28 tall, padding x SPACE_S, minimum hit width 48.
    - Filter pills: `CONTROL_S` 28 tall, fully round, padding x SPACE_M, sans Body; gap SPACE_S between pills; wrapped pill rows sit 48 apart.
    - Boxed icon buttons: `CONTROL_M` 32 × 32.
    - Text buttons: `CONTROL_L` 36 tall.
    - Option rows: `CONTROL_L` 36 tall, with the handle, ↓ and ✕ hit cells each 48 × 48.
    - Unsaved pill: 28.
  - Swap card: PANEL fill, 1 px BORDER edge, RADIUS, inner margin x SPACE_S and y 0, cards SPACE_S apart. Row 1 is one 48 band; each chip row is a 48 band, with chips SPACE_S apart.
  - Mockup reference (from `context.md`; px × 1.746 = dp): chip 30, pill 28, option row 46, button 37.5, card with one chip row 89 + 10 gap. These are guides, not tests. Task 7 lists the differences.
- **Desktop:** at `min_touch()` 28, the painted size equals the slot, as today. No desktop layout changes, except the cards, the editor header, the hint line, and the boxed icon buttons, which become square (28 × 28 instead of about 44 × 28).
- **Look:** step 4 tokens and type roles hold.
  - Gold is used only for selection and focus. The left-click bar and ink stay as today.
  - Filter pills keep the ruled look: SELECTED_FILL for the selected pill, an EDGE_CONTROL edge, no gold.
  - Hints and notes are in the sans (`widgets::muted`).
- **Hold timings:** `DRAG_HOLD` 0.25 s arms. `LONG_PRESS` 0.5 s is the menu threshold: on release for draggables, while held for everything else.
- **Accessible names:** they stay distinct, and the names pinned by tests are kept, except where a task says otherwise:
  - "Edit {name}", "Move {o}", "Move to bottom {o}", "Restore {o}", "Remove {o}" and "Back to swaps" stay.
  - "Delete line {name}" becomes the ⋯ menu's entry. The ⋯ button is "More for {name}".
  - Chips keep `chip_name`. "+ custom" is read as "+ custom".
- **Build and checks:**
  - `cargo test --workspace` green with no warnings; `cargo clippy --workspace --all-targets` clean.
  - `cargo apk check -p bankstander-android` in Task 7.
  - UI checks only through egui_kittest. Never launch the app.
- **Commits:** no attribution lines. Never commit Jagex data: screenshots and `items.json` stay uncommitted.

## Review Focus

1. **The desktop must not change.** At 1280×800, chips, buttons, pills and option rows have the same painted and hit sizes as before. Test: Task 1 `desktop_sizes_are_unchanged`.
2. **Keyboard focus on a compact control.** The focus ring hugs the painted box, not the larger slot, and Enter still activates the control. Test: Task 1 `focus_ring_hugs_the_visual`.
3. **A long line name on a 360 dp phone.** The name is cut with "…", and the context and ✎ stay on row 1 and on screen. Test: Task 3 `long_name_card_keeps_context_and_pencil_on_screen`.
4. **A finger that drifts during a hold.** A drift within the slop still opens the menu on release. A drift past the slop after arming drags. A drift before arming scrolls. Test: Task 5 `drift_within_slop_still_opens_the_menu_on_release`.
5. **An existing `display.txt` with four keys.** It keeps the user's herb choices and turns plant labels on. It must not fall back to the defaults. Test: Task 6 `old_display_file_keeps_choices`.

---

### Task 1: Compact visuals inside touch-sized hit slots

**Files:** `ui/theme.rs` (tokens), `ui/widgets.rs` (helpers; `chip`, `any_button`, `back_button`, `undo_button`, `more_button`, `filter_pills`, `underline_tabs_named`, focus rings), `app_layout_tests.rs` (painted-size and overlap tests), `app_visual_tests.rs:515–535` (pill test). Paths are under `crates/bankstander/src/`.

**Interfaces:**
- Produces in `theme`: `pub const CONTROL_S: f32 = 28.0; pub const CONTROL_M: f32 = 32.0; pub const CONTROL_L: f32 = 36.0;`
- Produces in `widgets`:
  - `pub fn painted_h(token: f32, text_h: f32) -> f32`: returns `(text_h + 2.0 * SPACE_XS).max(token.min(min_touch()))`.
  - `pub fn touch_slot(ui: &mut Ui, visual: Vec2, sense: Sense) -> (Rect /* visual */, Response /* over the slot */)`. The slot is `visual.max(Vec2::splat(min_touch()))`, and the visual is centred in it.
  - `pub fn touch_rect(visual: Rect, room: Rect) -> Rect`: the visual grown to `min_touch()` about its centre, then intersected with `room`.
  - `fn note_painted(ui: &Ui, name: &str, visual: Rect)`: records the painted box under `cfg(test)` and does nothing otherwise. Every compact control calls it with its accessible name.
  - `#[cfg(test)] pub(crate) fn painted_for_test(ctx: &egui::Context) -> Vec<(String, Rect)>`: the boxes from the last pass.
  - `focus_ring` and `focus_ring_rounded` take the visual `Rect` instead of reading `resp.rect`.
  - `pub enum ChipKind { Normal, LeftClick, Deprioritised, Add }`. `Add` has a dashed edge and muted ink, and its name is the plain text. Task 4 uses it for "+ custom".
- `action_button` keeps its full touch height and does not call `note_painted`.
- The boxed icon buttons (`back_button`, `undo_button`, `more_button`) are painted square: side `painted_h(CONTROL_M, text_h)`, which is 32 on the phone and 28 on the desktop.

- [ ] **Step 1: Write the failing tests.**
  - `widgets::tests::touch_slot_paints_small_and_hits_big` (under `phone_touch_for_test`):
    - `touch_slot(vec2(60.0, 28.0))` gives a response rect 60 × 48 and a visual 60 × 28 with the same centre.
    - `touch_slot(vec2(20.0, 28.0))` gives a response 48 wide.
  - `widgets::tests::touch_rect_stays_in_its_room`: `touch_rect(28×28 at (100,100), room)` is 48 × 48 when the room allows it. Clipped by a 40-tall room, it is 40 tall.
  - `widgets::tests::painted_h_is_the_token_on_the_phone_and_the_slot_on_the_desktop`:
    - Phone: `painted_h(CONTROL_L, 18.0) == 36.0`.
    - Desktop: `painted_h(CONTROL_L, 18.0) == 28.0`, and `painted_h(CONTROL_S, 26.0) == 34.0`.
  - `app_layout_tests::painted_sizes_follow_the_compact_spec`: runs the phone sweep's swaps and bank scenes at 412×915 under `phone_touch_for_test`. From `painted_for_test`:
    - chips and filter pills are 28 ± 0.5 tall;
    - "Back to swaps", "Undo" and every "More for …" are 32 × 32;
    - every other button is 36 tall;
    - each painted box lies inside the node rect with the same name.
  - `app_layout_tests::tap_targets_never_overlap`: on the Swaps list, the editor page (Battlestaff, 7 options) and Bank at 412×915, no two Button/Tab/CheckBox node rects overlap by more than 0.5 in both axes.
  - `app_layout_tests::desktop_sizes_are_unchanged`: at 1280×800 on Swaps and Bank, every chip, pill and button node is exactly as tall as its painted box, and that is `min_touch()`-sized (28) or the text height + 8, whichever is larger. The boxed icon buttons are 28 × 28.
  - `app_visual_tests::focus_ring_hugs_the_visual`: a focused chip under `phone_touch_for_test` has its 2 px gold ring stroke rect equal to the painted 28-tall box. Enter on a focused filter pill still selects it.
  - Change `app_visual_tests.rs:534`: the pills are painted `CONTROL_S` tall on the phone, and their node rects are ≥ `min_touch()`.
- [ ] **Step 2: Run them and confirm they fail:** `cargo test -p bankstander touch_slot touch_rect painted_h painted_sizes tap_targets_never desktop_sizes focus_ring_hugs`.
- [ ] **Step 3: Implement.**
  - `chip`, `any_button` (plain, primary, danger and named), the three boxed icon buttons, and each pill in `filter_pills` use `touch_slot`. Their paint and their focus ring go to the visual. `filter_pills` places its pills on a 48 grid of rows with visual gap SPACE_S.
  - `underline_tabs_named` gives each tab its text plus 2·SPACE_M of width and keeps the 48 band.
  - `button_size`, `button_height` and `pencil_width` keep returning slot sizes, so callers that reserve room are unchanged.
- [ ] **Step 4: Run `cargo test --workspace`.** `every_tap_target_is_touch_sized_on_the_phone` and `account_controls_are_touch_sized` stay green unchanged.
- [ ] **Step 5: Commit.** `Editor: compact painted controls inside touch-sized hit slots`

### Task 2: Session bar in one compact row

**Files:** `ui/session_bar.rs` (`bar`; a new `changes_pill`), `app_session_bar_tests.rs`.

**Interfaces:**
- Consumes: `touch_slot`, `note_painted`, `CONTROL_S`.
- Produces: `fn changes_pill(ui: &mut Ui, n: usize) -> Response` in `session_bar.rs`. It has the `unsaved_pill` look, painted `CONTROL_S` tall in a touch slot, and is read out as `change_count(n)`. `unsaved_pill` stays for the account card's marker, with an unchanged signature.
- The account chip: `chip_text` ("{account} ⏷") in the sans Body, TEXT ink, with no frame. It has a HOVER_FILL on hover, a focus ring and a touch slot, and is truncated with "…" to the room left. Its name stays the account. `note_session_bar` gets the chip's uncut slot width.

- [ ] **Step 1: Write the failing tests** in `app_session_bar_tests.rs`, at 412×915 under `phone_touch_for_test`, with 3 changes and something to undo:
  - `session_bar_is_one_compact_row`:
    - the account chip, Undo, "• 3 changes" and Save node rects share one row: their centres' y values differ by less than 1;
    - each node rect is ≥ 48 tall;
    - painted: the pill is 28, Save is 36 and Undo is 32.
  - `account_chip_has_no_frame`: no stroked rect is painted around the account text when it is not hovered.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`.** The `top_bar_one_row_edges_hold` thresholds in `app_adaptive_tests.rs` stay green. If the chip's measured width changes them, re-measure the thresholds in `ui/layout.rs` and say so in the commit.
- [ ] **Step 5: Commit.** `Editor: a compact session bar: plain account chip, small pill`

### Task 3: Swap list as cards, shorter header

**Files:** `ui/swaps.rs` (`LineEditor::show` and `line`, `name_row`, `SwapsView::header`), `ui/widgets.rs` (`pencil_button` → unboxed), `app_swaps_tests.rs`, `app_ui_tests.rs` (`edit_is_inline_pencil`, `line_rects`), `app_bank_tests.rs` (bank panel cards).

**Interfaces:**
- Consumes: `touch_slot`, compact `chip` (Task 1).
- Produces:
  - `widgets::pencil_button(ui, name) -> Response`: the painted pencil only, with no box (TEXT ink, with HOVER_FILL in its 32-dp centre square on hover or press), in a 48 × 48 slot. `pencil_width()` returns `min_touch()`.
  - `fn line_card(..)`: the card `egui::Frame` described in Global Constraints. An open line (detached editor) uses a SELECTED_FILL fill and a 1 px GOLD edge, and the name is no longer gold.
- Row 1 is laid out in a 48 band: the sprite slot, then `name_row` (the name is truncated; the context follows in Small MUTED), then the pencil right-aligned at the band's end. The chips follow in `horizontal_wrapped`, with `item_spacing = (SPACE_S, 0)`, so their slots abut row to row.
- Header: the tabs, the search and the pills as before. The hint line shows only `format!("{} of {} lines", visible.len(), f.lines.len())`, and only when the search is non-empty or the category is not "All".

- [ ] **Step 1: Write the failing tests.**
  - `app_swaps_tests::each_line_is_a_card`: at 412×915, for the first three visible lines:
    - one PANEL rect with a BORDER stroke contains the line's name, its "Edit {name}" node and all its chips;
    - the cards do not overlap;
    - the gap between them is SPACE_S ± 0.5;
    - no separator hline is painted between them.
  - `app_swaps_tests::pencil_is_unboxed_at_the_row_end`:
    - no stroked rect is painted around the pencil;
    - its node is 48 × 48;
    - its right edge is within SPACE_S of the card's inner right edge.
  - `app_swaps_tests::hint_shows_only_the_count_while_narrowed`:
    - no label contains "lines" with an empty search and "All";
    - with the Withdraw filter, "1 of 1 lines" is shown, and nothing contains "Tap a swap" or "Click a line".
  - `app_swaps_tests::long_name_card_keeps_context_and_pencil_on_screen`: at 360×800, a line renamed to 60 "W"s keeps its context label and "Edit {name}" on row 1 (centres within 1 of the name's), and `overflows` is empty.
  - Update `app_swaps_tests.rs:711` (the hint text goes) and `edit_is_inline_pencil` (it holds as written; keep it).
  - `app_bank_tests::bank_panel_lines_are_cards`: the bank panel's swap lines for an item are cards too.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Drop the `ui.separator()` after each line in `LineEditor::show`. Bump `line_key` (the cache key) with the card layout. The dense rows (Expanded) are unchanged.
- [ ] **Step 4: Run `cargo test --workspace`,** including the phone sweep and `only_lines_in_view_are_built`.
- [ ] **Step 5: Commit.** `Editor: one card per swap line with an inline pencil; the hint is just the count`

### Task 4: Compact line editor with Delete in ⋯

**Files:** `ui/widgets.rs` (`option_row`), `ui/swaps.rs` (`OptionList::show`, `LineEditor::editor_with`, a new `LineEditor::more`, `SwapsView::page`), `app_swaps_tests.rs`, `app_ui_tests.rs:325`, `app_adaptive_tests.rs:501,764`, `app_session_bar_tests.rs:1294`.

**Interfaces:**
- Consumes: `touch_slot`, `touch_rect`, `CONTROL_L`, `ChipKind::Add`.
- Produces:
  - `widgets::option_row(ui, id, text, kind, target, lifted) -> OptionRow`, with the same signature and the same names.
    - It is painted `CONTROL_L` tall, at the same fill and edge as today, in a 48 slot.
    - `handle`, `dash` and `remove` each have a 48 × 48 `touch_rect` hit within the slot: the handle at the left, then ↓ and ✕ at the right.
    - Glyphs: ≡ three bars (MUTED, LABEL while hovered or dragged), ↓ a plain arrow (MUTED, GOLD_INK in a SELECTED_FILL `CONTROL_M` box while restoring), ✕ (MUTED, DANGER while hovered). There are no dividers.
  - `pub(crate) fn LineEditor::more(&mut self, ui: &mut Ui, l: &SwapLine, i: usize) -> Option<Edit>`: draws `more_button(ui, "More for {name}")` with `more_menu` holding one entry, `MenuEntry { danger: true, ..MenuEntry::new("Delete line", Some(&l.name)) }`. Picking it returns `Edit::Delete(i)`.
- Layout:
  - Page: the header row is `back_button("Back to swaps")`, the name (Body HEADING, truncated) with the context (Small MUTED), then `more` right-aligned. `editor_with(Head::Page)` draws no head row.
  - Pane and Inline: `name_row`, then `more`, then "Done".
  - Then, in every head: `widgets::muted("The first is the left-click.")`, the option rows (`item_spacing.y = 0`), `widgets::muted("Available")`, and the chips with "+ custom" as `ChipKind::Add`, selected while its field is open.
  - `NewSwap` keeps its own hints and does not show the note.

- [ ] **Step 1: Write the failing tests.**
  - `app_swaps_tests::option_rows_are_compact` (412×915, Battlestaff page, 7 options):
    - every row is painted 36 ± 0.5 tall;
    - the rows' slots are 48 apart;
    - "Move {o}", "Move to bottom {o}" and "Remove {o}" are each 48 × 48 and inside their row's slot;
    - no vline is painted inside a row.
  - `app_swaps_tests::delete_line_is_in_the_more_menu`:
    - no "Delete line {name}" button shows until "More for {name}" is pressed;
    - pressing "Delete line {name}" in the menu deletes the line with the Undo snack.
    - Check this on the page (412×915), in the pane (1000×800) and in the bank panel (420×900).
  - `app_swaps_tests::editor_notes_and_available_chips`:
    - "The first is the left-click." is shown above the first row;
    - a label "Available" is shown;
    - "+ custom" is a Button named "+ custom" with a dashed edge;
    - "Available options" is gone.
  - `app_swaps_tests::page_header_names_line_and_context`: on the page, "Back to swaps", the name, its context label (e.g. "Bank · Deposit") and "More for {name}" have centres within 1 of each other in y.
  - Update the "Delete line {name}" callers listed in Files to press "More for {name}" first. Change `app_swaps_tests.rs:70–86` to: row painted ≥ 36, cells ≥ 48. Change `:108` to "Available".
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`,** including `flick_on_handle_scrolls`, `hold_then_drag_handle_reorders` and the phone sweep.
- [ ] **Step 5: Commit.** `Editor: compact option rows, Delete line in the editor's ⋯ menu`

### Task 5: Menus on draggables open on release

**Files:** `ui/widgets.rs` (`menu`, `drag_gesture`, a new `choose_option_on_release`, tests), `ui/bank/grid.rs` (tag strip, items), `ui/swaps.rs` (`LineEditor::menu` for chips), `app_bank_tests.rs`, `app_swaps_tests.rs`.

**Interfaces:**
- Produces: `pub fn choose_option_on_release(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize>`.
  - With a mouse it behaves like `choose_option`: a secondary click opens the menu at once.
  - On touch, it never opens while the press is down. egui's `long_touched` secondary click is ignored while the touch is down.
  - On the release pass it opens, at the press origin, if the press stayed within the slop and lasted at least `LONG_PRESS`. It then sets the hold flag, so `tapped` is false on that pass.
  - `menu` gains a private `MenuOpen { WhileHeld, OnRelease, Tap }` in place of its `tap_opens: bool`.
- `drag_gesture`: unchanged, except that an `Armed` hold is no longer disarmed when it reaches `LONG_PRESS`. Under `OnRelease` the menu is never open during the press, so its `menu_open` branch only ever disarms for `WhileHeld` widgets.
- Callers switch from `choose_option` to `choose_option_on_release`: `grid.rs` tag menu and item menu, and `swaps.rs` `LineEditor::menu` when it is called for a chip. `name_row` keeps `choose_option`. Split `LineEditor::menu(resp, l, i, on_release: bool)`.

- [ ] **Step 1: Write the failing tests.**
  - `widgets::tests::release_menu_opens_on_a_still_release_after_500_ms`: a touch held still for 0.6 s:
    - the menu is not open before the release;
    - after the release it is open;
    - nothing is picked and `tapped` is false.
  - `widgets::tests::release_menu_hold_then_move_drags`: `touch_drag_gestures(0.6)`, with a `drag_frame` using `choose_option_on_release`:
    - it ends `[.., Started, Dragging, Released]`;
    - the menu never opens.
    - This replaces `touch_held_500_ms_opens_no_drag`, which keeps its old meaning with a `WhileHeld` frame under a new name, `while_held_menu_disarms_at_500_ms`.
  - `widgets::tests::release_menu_short_hold_is_a_tap`: a release after 0.3 s is `tapped`, and no menu opens.
  - `widgets::tests::drift_within_slop_still_opens_the_menu_on_release`:
    - a drift of half the slop during a 0.6 s hold, then a release, opens the menu;
    - a drift past the slop after 0.3 s (armed) gives `Started` and no menu;
    - a drift past the slop at 0.1 s gives no gesture and no menu.
  - `widgets::tests::release_menu_secondary_click_opens_at_once`: a mouse secondary click opens it on that pass.
  - `app_bank_tests::long_hold_then_move_drags_an_item`: `finger_drag` of an item with `hold` = 8 frames (0.8 s) onto an empty cell moves the item, and "Choose Option" is absent.
  - `app_bank_tests::long_hold_then_move_reorders_tags`: the same on the tag strip.
  - `app_swaps_tests::long_hold_then_drag_chip_reorders`: `hold_then_drag_chip_reorders` with `hold` = 8.
  - Keep `long_press_on_a_tag_opens_its_menu_and_does_not_reorder` (it releases, then checks the menu).
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** The armed gold ring stays until release, as the cue that a move drags.
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: a held bank item or chip drags when moved; its menu opens on release`

### Task 6: Labels for potted tree seedlings and saplings

**Files:** `herb_labels.rs`, `ui/theme.rs` (`WATERED`), `ui/settings.rs` (`display_section`), `app_bank_tests.rs`.

**Interfaces:**
- Produces in `herb_labels`:
  - `pub enum PlantStage { Seedling, Watered, Sapling }`, and a new `HerbKind::Plant(PlantStage)`.
  - `struct Tree { name: &'static str /* lower case, e.g. "oak" */, medium: &'static str, short: &'static str }` and `const TREES: &[Tree]`.
  - `classify(item_name) -> Option<(HerbKind, usize)>`: for `Plant`, the index is into `TREES`. Matching is on "{name} seedling", "{name} seedling (w)" and "{name} sapling", case-insensitive.
  - `label` reads `s.plants` for `Plant`. `ink(Plant(Watered))` is `theme::WATERED`, and every other `Plant` is white.
  - `LabelSettings { seeds, herbs, grimy, plants: bool, length }`, with `plants: true` by default.
  - `render` writes `plants=` after `grimy=`. `parse` requires seeds, herbs, grimy and length, and accepts `plants` as optional (true when missing).
- `theme::WATERED: Color32 = from_rgb(0x6f, 0xb8, 0xe8)`.
- Settings: `widgets::checkbox(ui, &mut s.plants, "Tree seedlings and saplings")` after "Grimy herbs". The muted line becomes "Labels on item slots for herbs, herb seeds and potted trees, like RuneLite's Item Identification."
- Table (medium, short):
  - Oak (Oak, OAK), Willow (Willow, WIL), Maple (Maple, MAP), Yew (Yew, YEW), Magic (Magic, MAG), Redwood (Red, RED)
  - Teak (Teak, TEAK), Mahogany (Mahog, MAH), Camphor (Camph, CAM), Ironwood (Iron, IRN), Rosewood (Rose, ROS)
  - Apple (Apple, APP), Banana (Banana, BAN), Orange (Orange, ORA), Curry (Curry, CUR), Pineapple (Pine, PINE), Papaya (Papaya, PAP), Palm (Palm, PALM), Dragonfruit (Dragon, DRAG)
  - Calquat (Calq, CALQ), Celastrus (Celas, CEL), Spirit (Spirit, SPI), Crystal (Crys, CRY)

  If RuneLite's `ItemIdentification` SAPLING entries (the file the module header cites) label a tree differently, RuneLite wins: update the table and the test together. Extend the module doc: the plant names are matched by item name, and the watered tint is the app's own.

- [ ] **Step 1: Write the failing tests** in `herb_labels::tests`:
  - `classify_potted_trees`:
    - "Oak seedling" → Plant(Seedling), "Oak seedling (w)" → Plant(Watered), "Oak sapling" → Plant(Sapling);
    - "MAHOGANY SAPLING", "Dragonfruit seedling (w)" and "Crystal sapling" are classified;
    - all three stages of a tree share one index.
  - `classify_ignores_quest_saplings_and_seeds`: "Auguste's sapling", "White tree sapling", "Acorn", "Oak seed" and "Seedling" → None.
  - `plant_labels_respect_the_switch_and_length`:
    - short "OAK", medium "Oak";
    - `plants = false` → None;
    - the watered ink is `WATERED`, and the others are white.
  - `old_display_file_keeps_choices`: `parse("seeds=false\nherbs=true\ngrimy=false\nlength=medium\n")` gives seeds false, grimy false, Medium and plants true.
  - `settings_roundtrip_and_corrupt_is_default`: extend it with `plants: false`.
  - `app_bank_tests::bank_grid_shows_plant_labels`: with "Oak seedling", "Oak seedling (w)" and "Magic sapling" in a tag, the labels "OAK", "OAK" and "MAG" are painted. The (w) one is in `WATERED`. With the Settings checkbox off, none are painted.
- [ ] **Step 2: Run them and confirm they fail:** `cargo test -p bankstander herb_labels plant_labels`.
- [ ] **Step 3: Implement.** Every `LabelSettings` literal in tests gets `plants`. `accounts/mod.rs` only names the type and needs no edit.
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: slot labels for potted tree seedlings and saplings`

### Task 7: Side-by-side check against the mockups, and the APK

- [ ] **Step 1: Add `density_screenshots`** (ignored, wgpu) to `app_layout_tests.rs`, beside `swap_editor_screenshots`. At 412×915 and scale 2.625, it renders:
  - the Swaps list with 3 changes pending (the session bar with Undo and the pill), the search empty and "All";
  - the same list under the Deposit filter;
  - the Battlestaff line editor page (7 options, "+ custom" closed);
  - the same page with the ⋯ menu open;
  - Bank, with a tag holding herbs, herb seeds, "Oak seedling", "Oak seedling (w)" and "Magic sapling";
  - Settings › Display.
- [ ] **Step 2: Run** `cargo test -p bankstander -- --ignored density_screenshots swap_editor_screenshots bank_screenshots herb_label_screenshots fit_screenshots adaptive_screenshots`.
- [ ] **Step 3: Compare with the mockups.** Open the PNGs beside the "Route B on the phone" mockups in `mockups.html`. Measure the app's painted boxes from `painted_for_test`, or from the PNG divided by 2.625. Write `.superpowers/sdd/2026-12-16-ux-step6-density/comparison.md`, a table with one row per element:
  - Elements: session bar, Save, unsaved pill, search, filter pill, card, chip, ✎, editor header, option row, ↓ ✕, "Available" chips, action button, bottom navigation, bank cell, labels.
  - Columns: element | mockup px | mockup dp (×1.746) and text-proportional dp (from `context.md`) | app dp | same / differs, and why.
  - Under the table, list the remaining differences for the user. Known ones to confirm or strike:
    - the card is 104 dp vs 89 dp (48-dp bands);
    - the pills keep the ruled edge, with no BAR fill;
    - the option row's first entry keeps ↓ ✕ (the mockup shows "left-click");
    - the bottom navigation is text-only;
    - the session bar is 48 dp vs 60.

  Fix any clipped text, overlap or stray gold, test-first where it can be tested.
- [ ] **Step 4: Run `cargo test --workspace`, `cargo clippy --workspace --all-targets` and `cargo apk check -p bankstander-android`.**
- [ ] **Step 5: Commit** the fixes and `comparison.md` (no PNGs): `Editor: density fixes from the mockup comparison`.
- [ ] **Step 6: Build the APK** (controller): `cargo apk build -p bankstander-android --release`.
