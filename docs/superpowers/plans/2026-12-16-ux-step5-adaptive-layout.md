# UX step 5: adaptive layout — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One app, three size classes: the desktop gets list+editor and tags|grid|inspector panes, and the phone keeps its thumb-first layout with a bottom navigation bar.

**Architecture:** A shared `Size` (Compact < 600, Medium 600–1023, Expanded ≥ 1024, `short` = height < 480) is computed once in `App::layout` from the safe rect and passed down to every screen inside a `Room`. Screens choose their panes from it with egui `Panel::left/right` + `CentralPanel`, as the bank already does. The app chrome (top bar, bottom navigation, action bar, job strip, toasts) is placed from the same `Room`.

**Tech Stack:** Rust, egui/eframe 0.35, egui_kittest (+ wgpu screenshot tests, ignored by default). Android via cargo-apk (NativeActivity; Java dialogs in `crates/bankstander/java`).

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md` — "Step 5: adaptive layout" (binding), with step 2 (session bar, job strip, toasts), step 3 (Back order, page/pane for the editor) and "Testing". Layout proposal: `docs/superpowers/specs/references/2026-12-15-ux-review/3-mobile-desktop.md`, Option B. Code map: `.superpowers/sdd/2026-12-16-ux-step5-adaptive-layout/context.md`.

## Decisions (for the rulings log)

1. **Size source.** `Size` is computed from the safe rect (insets removed) in `App::layout` and passed down in a `Room`. Later tasks add the top-bar action slot and the job label to the `Room`.
2. **Medium below 840.** Spec gap: Medium has the pane only from 840. Between 600 and 839, the line editor opens as the full-screen page, as on Compact.
3. **Medium from 840.** The editor is a fixed right pane (420 pt, at most 50 %). It shows only while a line or New swap is open. The list keeps its chip rows.
4. **Expanded list pane.** On the left, resizable: default 440, range 320 to 60 % of the width. Its width lives in egui memory, which eframe persists on desktop. No app storage key.
5. **Dense rows (Expanded only).** One row per line, `row_min()` tall: the sprite, the name, then the options as text ("Deposit-All · Deposit-5 · …", left-click in gold ink, the rest muted, truncated), and the context label at the right. The selected row is SELECTED_FILL with a gold edge. Hold or right-click opens the line menu. There are no chips and no drag in dense rows: moving happens in the editor.
6. **New swap.** In the pane on Medium ≥ 840 and on Expanded. Inline at the top of the list (as today) on Compact and on Medium < 840.
7. **Keyboard.** ↑/↓/Enter/Del act only on Swaps at Expanded, and not while typing or under a modal or menu. Del deletes the selected line with the Undo snack and no confirm. Escape closes the editor (existing Back). Ctrl+F on Bank at Expanded focuses the inspector's search.
8. **Inspector.**
   - Underline sub-tabs "Add items" and "Bank swaps"; width `clamp(0.3·w, 360, 480)`.
   - The icon and New tag pickers take over the inspector, with Close.
   - In Add items, a ✓ marks an item already in the open tag.
   - Android keeps the native add dialog below Expanded.
9. **Bank Back.** Rename, the bank swaps line editor and the New bank swap chooser are mutually exclusive: opening one closes the others. Back closes the one that is open. Then it closes the side panel (Compact/Medium) or clears the selection (Expanded). The inspector itself never closes.
10. **Accounts at Expanded.**
    - Left column: the cards, at most 560 pt wide.
    - Right column: the open account's details: short name, place, status, "Last saved", changes per area, and the buttons "Copy settings to accounts…" and "Backups…".
    - Remove and Delete stay in ⋯ only.
    - With nothing open, the right column reads "No account open. Tap an account to edit it."
11. **Ground at Expanded.** `clamp(floor(w / 360), 2, 3)` columns. Each cell has the name with its Remove right beside it.
12. **Width caps.**
    - Readable width: 720 pt for single-column content (Settings, and Accounts and Ground below Expanded).
    - Two-column Accounts: at most 1200 pt.
    - Action-bar primary buttons: at most 360 pt, centred.
13. **Window minimum size.** 360×480: the smallest tested phone width and the `short` threshold, so a desktop window is never Compact and short at once.
14. **Bottom navigation (Compact).**
    - Text only: there is no licensed icon set, and the pixel fonts lack the glyphs.
    - Five cells: Accounts · Swaps · Bank · Ground · ⚙. Each is `min_touch() + SPACE_S` tall. The selected cell has gold ink and a 2 pt gold top line.
    - Ground items shows "Ground"; its accessible name stays "Ground items". The ⚙ cell is named "Settings".
15. **Top bar.** On Compact it holds only the session bar (no top bar on Settings). On Medium and Expanded it holds the tabs and the session bar in one row. `INLINE_BAR` (760) goes.
16. **Action in the top bar.** When `short` and not Compact, at any width, the screen's action moves into a 160 pt slot between the tabs and the session bar.
17. **Job strip.** Directly above the action bar, or above the navigation on screens without one, as spec step 2 says. Toasts sit `SPACE_S` above the topmost bottom chrome drawn that frame.
18. **Quiet return read.** The focus-return disk check runs in its own slot, which `busy()` does not count: no strip, and Save stays enabled. Any job that starts, Save included, drops it; Save runs its own check.
19. **Toast stack.** One Area per toast, keyed by a stable toast id. The stack is built from the bottom using each toast's own last height, so when an older toast expires, the newer ones don't move.
20. **Desktop touch.** The first touch on a desktop touch screen never drags without the 250 ms hold. Scrolling on that very first touch is best effort.

## Global Constraints

- **Size classes (exact):** Compact < 600, Medium 600–1023, Expanded ≥ 1024 (points of the safe rect's width); `short` = height < 480. The Swaps editor pane on Medium from 840. These replace the per-screen `720` / `480` checks; no screen measures its own breakpoint.
- **Build and checks:**
  - `cargo test --workspace` green with no warnings; `cargo clippy --workspace --all-targets` clean.
  - `cargo apk check -p bankstander-android` when Android or Java code is touched.
  - UI checks only through egui_kittest (role and label queries, phone sizes from `app_layout_tests.rs`, the overflow checks). Never launch the app.
- **Touch targets:** 48 dp on the phone (`min_touch()` under `phone_touch_for_test`); desktop controls at least 28.
- **Accessible names:** they stay distinct. Names pinned by tests are kept: the list is in `context.md` under "Accessible names pinned by tests". The screen tabs "Accounts", "Swaps", "Bank", "Ground items" and "Settings" keep their names in the bottom navigation.
- **Anti-goals:**
  - A worse phone: the Compact layout keeps today's bank panel at the bottom and the native add dialog.
  - Silent edits: no new path edits without an undo snack where step 3 gives one.
- **Look:** step 4 tokens and type roles hold. Gold is used only for selection and focus.
- **Commits:** no attribution lines. Never commit Jagex data (screenshots stay uncommitted).

## Review Focus

1. **Crossing a class edge mid-task.** Rotating the phone, or resizing the window across a class edge, while a line editor, page, inspector tab, rename or drag is open. Nothing is lost, and no editor stays open for a line that is no longer shown. Tests: Task 3 `resizing_across_classes_keeps_the_open_line`; Task 2 `resizing_keeps_the_selected_item`.
2. **Phone keyboard.** With the keyboard up in the full-screen page or the New tag picker, the field can still scroll above it (`keyboard_room` kept). Test: Task 3 `page_keeps_keyboard_room`.
3. **Back on the Compact page.** Back closes the page, not the screen; a second Back goes to Accounts. Test: Task 3 `back_closes_the_page_then_the_screen`.
4. **Safe-area insets.** A cutout on the left in landscape and the system navigation bar at the bottom: no navigation cell, action bar or toast is drawn under an inset. Test: Task 5 `chrome_stays_inside_the_insets`.
5. **Undo of a Del.** After Del at Expanded and its Undo, the selection and the editor never point at the wrong line. Test: Task 3 `undo_after_delete_keeps_selection_valid`.

---

### Task 1: Shared size classes (no visible change at the tested sizes)

**Files:**
- Create `ui/layout.rs` and register it in `ui/mod.rs`.
- Modify `app.rs` (`layout`, pass `room`), `ui/swaps.rs` (`WIDE_HEADER`, `SHORT_VIEW` go), `ui/bank/mod.rs` (`WIDE` goes), `ui/ground.rs`, `ui/accounts/mod.rs`, `ui/settings.rs` (signatures), and `lib.rs` (window options).
- Tests: unit tests in `ui/layout.rs`; new `app_adaptive_tests.rs`, registered beside the other `#[path]` modules in `app_ui_tests.rs`.

All paths are under `crates/bankstander/src/`.

**Interfaces:**
- Produces in `ui::layout`:
  - `pub enum SizeClass { Compact, Medium, Expanded }`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Size { pub class: SizeClass, pub short: bool, pub width: f32 }`
  - `impl Size { pub fn of(safe: egui::Vec2) -> Size; pub fn compact(self) -> bool; pub fn expanded(self) -> bool; pub fn swaps_pane(self) -> bool /* !compact && width >= SWAPS_PANE_MIN */; pub fn action_on_top(self) -> bool /* short && !compact */ }`
  - consts `MEDIUM_MIN = 600.0`, `EXPANDED_MIN = 1024.0`, `SHORT_BELOW = 480.0`, `SWAPS_PANE_MIN = 840.0`, `READABLE_W = 720.0`, `TWO_COLUMN_W = 1200.0`, `ACTION_MAX_W = 360.0`
  - `#[derive(Clone, Debug)] pub struct Room { pub size: Size }` (Task 5 adds fields)
  - `pub fn readable<R>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R`: a centred column at most `max_w` wide. It is used from Task 4.
- Every screen's `ui` takes `room: &Room` right after `ui`: `SwapsView::ui`, `BankView::ui`, `GroundView::ui`, `AccountsScreen::ui`, `SettingsScreen::ui`.
- `lib.rs`: `fn native_options() -> eframe::NativeOptions` (desktop), with `.with_min_inner_size([360.0, 480.0])`.
- Mapping: the bank's side panel goes beside the grid when `!size.compact()`, where it was `≥ 720`. The swaps header shares a row when `!size.compact()`. The header scrolls with the list when `size.short`. `INLINE_BAR` stays until Task 5.

- [ ] **Step 1: Write the failing tests.**
  - `layout::tests::classes_at_the_edges`: 599 → Compact, 600 → Medium, 1023 → Medium, 1024 → Expanded; `short` at height 479, not at 480.
  - `swaps_pane_from_840`: 839 → false, 840 → true, Compact → false.
  - `action_on_top_only_when_short_and_wide_enough`: (915, 412) → true; (412, 915) → false; (500, 400) → false.
  - `app_adaptive_tests::size_comes_from_the_safe_area`: at 640×800 with `safe_area = [48, 0, 0, 0]`, the room's class is Compact. Read it from a test hook `App::room_for_test()`.
  - `screens_fit_at_class_edges`: at (599, 800), (600, 800), (1023, 700) and (1024, 700), on every screen, `overflows` is empty.
  - `window_has_a_minimum_size`: `native_options().viewport.min_inner_size == Some(vec2(360.0, 480.0))`.
- [ ] **Step 2: Run them and confirm they fail:** `cargo test -p bankstander layout:: adaptive_tests::`.
- [ ] **Step 3: Implement.** Remove `WIDE`, `WIDE_HEADER` and `SHORT_VIEW`. `grep -n "720\|480" ui/` finds no breakpoints left.
- [ ] **Step 4: Run `cargo test --workspace`.** All existing tests stay green unchanged: no visible change at 360/412/915/1000/1280.
- [ ] **Step 5: Commit.** `Editor: shared size classes (Compact, Medium, Expanded, short) instead of per-screen widths`

### Task 2: Bank at Expanded: tags | grid | inspector

**Files:**
- Modify `ui/bank/mod.rs` (`draw`, `back`, `set_side`, `Op`, `Source`, new `InspectorTab`), `ui/bank/side.rs` (inspector, inline add list), `ui/bank/grid.rs` (drop from the inspector, rename row), `add_dialog.rs` (`row` made shareable) and `ui/widgets.rs` (`touch_screen` / `drag_gesture` fix if Step 1 shows one is needed).
- Also `app.rs`: Ctrl+F on Bank.
- Tests: `app_adaptive_tests.rs`, `app_bank_tests.rs`.

**Interfaces:**
- Consumes `Room`, `Size::expanded()`.
- **Ops and drag sources:** `Op::AddItemAt(i32 /*id*/, i32 /*col*/, i32 /*row*/)`, which calls `BankState::add_item(id, col, row)` (an occupant moves to the first free cell). `Source::New(i32)`: a row dragged from the inspector.
- **Inspector tabs:** `enum InspectorTab { AddItems, BankSwaps }` as a `BankView.tab` field.
  - Expanded draws `Panel::right("bank-inspector")` at all times. If a picker is open (`Side::Picker`), the picker is shown with its Close. Otherwise it shows `underline_tabs_named` with "Add items" | "Bank swaps", whose accessible names are the same as their text.
  - Bank swaps with no item shows "Tap an item to see its bank swaps." At Expanded the swaps head shows the item without the Close button.
  - Tapping an item sets `Side::Swaps(id)` and `tab = BankSwaps`.
- **Add items tab:**
  - A field labelled "Search items to add" (distinct from the picker's "Search items"), then the result rows, then `add_dialog::limit_note`.
  - A tap on a row without ✓ is `Op::AddItem`. A drag onto a grid cell is `Op::AddItemAt`.
  - `add_dialog`'s `row` becomes `pub(crate) fn result_row(ui: &mut Ui, sprites: &mut Sprites, r: &AddRow, sense: Sense) -> Response`, with `pub(crate) type Sprites = HashMap<PathBuf, Option<egui::TextureHandle>>`. The inspector uses `widgets::drag_sense(ui, Sense::click_and_drag())`.
  - At Expanded there is no "+ Add items" action bar.
- **Medium and Compact:** unchanged. Side panel right (340) or bottom, "+ Add items" opens the modal (the native dialog on Android).
- **Mutually exclusive modes:** `fn open_rename(&mut self, i: usize)` closes the line editor and the chooser. Opening a line editor or the chooser (detected after `lines.show`) drops `renaming` and surrenders its focus (rulings: T5).
- **`back()` order:**
  1. The one open mode (rename, chooser or line editor).
  2. A picker.
  3. On Compact/Medium the side panel; on Expanded `selected = None`, with the tab left as is.
  4. Otherwise false.
- **Ctrl+F:** `App::shortcuts` on Bank at Expanded sets `bank.focus_search = true`. That switches to Add items and focuses its field.
- **Cell tooltips:** cells keep their hover tooltip (`item_tooltip`, the name plus "Item {id}"), pinned here.

- [ ] **Step 1: Write the failing tests** (`app_adaptive_tests.rs` unless noted).
  - **`expanded_bank_has_three_panes`.** At 1280×800: "Add items" and "Bank swaps" tabs exist; no "+ Add items" button. Tag strip right ≤ grid left, and grid right ≤ inspector left.
  - **`inspector_adds_without_a_modal`.** Type "ranarr" into "Search items to add", then tap "Ranarr seed". The open tag gains 5295. No modal opens (`modal_this_frame` false). The row now reads as selected (✓).
  - **`drag_from_inspector_places_item_at_cell`.** A mouse drag of the "Ranarr weed" row onto cell (3, 0) puts 257 at (3, 0). The former occupant of (3, 0) is at the first free cell. `dirty == [Preferences2]`.
  - **`tapping_an_item_shows_its_bank_swaps`.** Tapping Magic secateurs selects the "Bank swaps" tab and shows "+ New bank swap".
  - **`cells_have_name_tooltips`.** Hovering a cell for 1 s paints "Magic secateurs".
  - **`back_closes_one_bank_mode_at_a_time`.** At 412×915 and at 1280×800:
    - Open the swaps line editor ("Edit Magic secateurs"), then rename a tag. The editor is closed.
    - Back closes the rename and leaves `text_edit_focused` false.
    - Back again closes the panel (phone), or clears the selection (Expanded, where the inspector is still shown).
    - A third Back goes to Accounts.
  - **`resizing_keeps_the_selected_item`.** Selected at 1280×800, then resized to 412×915: the same item is selected and its swaps panel is open at the bottom.
  - **`ctrl_f_on_expanded_bank_focuses_the_inspector_search`.**
  - **`first_touch_on_a_desktop_touch_screen_needs_the_hold`** (`app_bank_tests.rs`). OS left as Windows, no earlier touch event. Use a `desktop_finger` helper (like `finger` without `set_os`). A flick that starts on an item moves nothing and `dirty()` stays empty. Then a 300 ms hold and a move drags the item, as on the phone.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** For the desktop touch test, if the first touch drags at once because egui hit-tests with last frame's mouse drag sense: in `drag_gesture`'s touch path, while `Hold::Waiting`, a widget that egui is already dragging is let go (`ctx.stop_dragging()`), and `touch_screen` counts a `Touch` event in this frame's raw input. Scrolling on that first touch is best effort (Decision 20).
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: desktop bank with tags, grid and a persistent inspector; Back closes one bank mode at a time`

### Task 3: Swaps: page, pane and dense list

**Files:**
- Modify `ui/swaps.rs` (`SwapsView::ui` and `view`, `LineEditor` split into a list row and an editor, dense row, keys) and `app.rs` (Back stays through `SwapsView::back`).
- Tests: `app_adaptive_tests.rs`, `app_swaps_tests.rs` and `app_layout_tests.rs` (update `list_clear_of_bar` and the 1000×720 edit tests to the pane).

**Interfaces:**
- **`LineEditor` splits:**
  - `LineEditor::detached(base: egui::Id) -> LineEditor`: never expands a line inline. `SwapsView` uses it; the bank panel keeps `new` (inline).
  - `pub fn editing(&self) -> Option<usize>` and `pub fn edit(&mut self, line: Option<usize>)`.
  - `pub fn editor(&mut self, ui: &mut Ui, f: &SwapFile, i: usize, menus: Option<&MenuIndex>) -> Option<Edit>`: the name row (name, context, "Delete line {name}", "Done") and the `OptionList`. The inline path calls it too.
  - `pub fn dense_row(&mut self, ui: &mut Ui, f: &SwapFile, i: usize, selected: bool, menus, sprites) -> (Response, Option<Edit>)`: Decision 5. The response's accessible name is "Edit {name}", as the ✎ is today, so tests keep finding the line.
- **`SwapsView` by size:**
  - **Compact, and Medium < 840.** While `editing().is_some()`, a full-screen page replaces the list. A top row holds ← (named "Back to swaps") and the line's name. Then `editor()` scrolls with `keyboard_room`. The action bar holds "Done", which closes the page.
  - **Medium ≥ 840.** The list (chip rows) sits in the central panel. While editing or New swap is open, `Panel::right("swaps-editor")` (420, at most 50 %) holds `editor()` or the New swap form.
  - **Expanded.**
    - The list is in `Panel::left("swaps-list").resizable(true)` (Decision 4): header, dense rows, and its own action bar "+ New swap".
    - The `CentralPanel` holds the editor, the New swap form, or the muted line "Pick a line, or + New swap".
    - `SwapsView.selected: Option<usize>`. A click on a row selects it and edits it.
- **Keys at Expanded** (Decision 7; consumed in `SwapsView::ui`): ArrowDown/ArrowUp move `selected` through the visible rows and scroll it into view. Enter sets `edit(selected)`. Delete yields `Edit::Delete(selected)`.
- **`back()`** is unchanged in order: the editor or page, then New swap.
- **Resize:** a resize keeps `editing`. If the line is no longer visible, the editor closes (as today).

- [ ] **Step 1: Write the failing tests.**
  - **`compact_edit_opens_a_page`.** At 412×915, tap "Edit Battlestaff" (the first Battlestaff line). No other line's "Edit …" is on screen. "Back to swaps" and "Done" are; so is "Remove Deposit-All". Tapping "Done" brings the list back.
  - **`medium_below_840_uses_the_page`** at 700×800.
  - **`medium_from_840_edits_in_a_right_pane`.** At 1000×720, the editor rows' left edge ≥ the list's right edge, and other lines' "Edit …" are still shown.
  - **`expanded_has_list_and_editor_panes`.** At 1280×800, every dense row is ≤ `row_min() + 1` tall, and "Pick a line, or + New swap" is shown. A click on a row shows its editor in the central pane.
  - **`expanded_new_swap_opens_in_the_pane`.** "New swap: Worn" is right of the list.
  - **`expanded_keys_move_select_edit_delete`.** ↓ ↓ Enter edits visible row 1. Del removes that line: lines −1, and the "Undo Removed …" snack shows. Ctrl+Z brings it back.
  - **`keys_ignored_while_typing_in_search`.**
  - **`list_pane_is_resizable`.** Dragging the pane edge 100 pt right widens the list by about 100. Dragging it to 100 stops at 320.
  - **`resizing_across_classes_keeps_the_open_line`.** Editing at 1280×800, then resized to 412×915, shows the page of the same line; back to 1280 shows the pane.
  - **`page_keeps_keyboard_room`.** At 412×915 with `text_input` reporting a 300 pt keyboard, the custom option field scrolls above it.
  - **`back_closes_the_page_then_the_screen`.**
  - **`undo_after_delete_keeps_selection_valid`.** Del on the last row, then Undo: `selected` is in range and the editor shows the restored line or none.
  - Update `landscape_list_has_room_and_bar_does_not_overlap`: 915×412 is Medium ≥ 840, so edit mode is the pane. Assert that the list and the pane are both clear of the bar.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: swaps editor as a page on the phone and a pane on wider screens; dense desktop list with keys`

### Task 4: Accounts and Ground at Expanded; width caps

**Files:**
- Modify `ui/accounts/mod.rs` (`ui`, new `details`), `ui/ground.rs` (`ui`, `row`), `ui/settings.rs` (`ui`), `ui/widgets.rs` (`primary_button_wide` callers cap at `ACTION_MAX_W`), `ui/bank/mod.rs` and `ui/swaps.rs` (action bar callers).
- Tests: `app_adaptive_tests.rs`.

**Interfaces:**
- Consumes `layout::readable`, `READABLE_W`, `TWO_COLUMN_W`, `ACTION_MAX_W`.
- **Accounts at Expanded** (Decision 10): `fn details(&mut self, ui: &mut Ui, ws: &Option<Workspace>, idle: bool, out: &mut Outcome)`.
  - The title is `self.accounts.short(a)` (not the full label, so the chip's name stays unique). Then `place_label`, `card_status`, `last_saved`, and the `changes_by_area` lines.
  - The buttons "Copy settings to accounts…" and "Backups…" (the latter only with backups) reuse `open_copy` / `ask_backups`.
  - Below Expanded: one column inside `readable(READABLE_W)`.
- **Ground at Expanded:** `show_rows` over `ceil(n / cols)` rows of `cols` cells (Decision 11). Each cell is `row()` drawn at cell width, so Remove sits beside its name. Below Expanded, the list is inside `readable(READABLE_W)`.
- **Settings:** content inside `readable(READABLE_W)` at every size; it is full width when narrower.
- **Action bars:** "+ New swap", "+ Add items" and "+ Hide items" are `min(available, ACTION_MAX_W)` wide and centred.

- [ ] **Step 1: Write the failing tests.**
  - **`expanded_accounts_has_two_columns`.** At 1280×800 with the main account open and one hidden ground item added, every "Open …" card's right ≤ the details column's left. The details show "Test Main", "Personal", "Copy settings to accounts…" and the change line "Ground items: 1". There is exactly one Button named "Test Main · Personal" (the chip).
  - **`expanded_accounts_without_an_open_account`.** It reads "No account open. Tap an account to edit it."
  - **`ground_uses_columns_on_desktop`.** At 1280×800 with 10 hidden names, the names have at least 2 distinct left x values. For each name, `Remove {name}`.left − the name's right < 120.
  - **`settings_is_capped_at_readable_width`.** At 1536×864, every Settings widget spans ≤ 720 + 2·SPACE_S and the column is centred (±2 pt).
  - **`action_buttons_are_capped`.** At 1536×864, "+ Hide items" width ≤ 360, centred in its bar.
  - Phone sweep: `every_screen_and_dialog_fits_the_phone_width` and `every_tap_target_is_touch_sized_on_the_phone` stay green.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: two-column Accounts and Ground columns on desktop; readable width caps`

### Task 5: Phone bottom navigation and the chrome around it

This task carries item 1: the session bar, job strip and toast placement.

**Files:**
- Modify `app.rs` (`layout`, `screen_bar`, `INLINE_BAR` goes), `ui/layout.rs` (`Room` fields), `ui/widgets.rs` (`bottom_nav`, `action_bar`, bottom-chrome edge), and `ui/session_bar.rs` (`job_strip`; toasts read the edge).
- Tests: `app_adaptive_tests.rs`, `app_layout_tests.rs`, `app_session_bar_tests.rs`.

**Interfaces:**
- **`Room` gains** `pub top_slot: Option<Rect>` (the action's place in the top bar, Decision 16) and `pub job: Option<String>` (the job strip's label).
- **Bottom navigation:** `widgets::bottom_nav<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str /*shown*/, &str /*name*/)]) -> bool`. Cells are equal width, `min_touch() + SPACE_S` tall, pixel `"label"` face, selected per Decision 14, and `WidgetInfo::selected(Button, …, name)`.
- **`App::layout` order on Compact:**
  1. `Panel::bottom("nav")` (outermost, inside the safe rect).
  2. `Panel::top("top")` with the session bar only (none on Settings).
  3. The screen.

  On Medium and Expanded, `Panel::top("top")` holds the tabs, the ⚙, the `top_slot` when `action_on_top()`, and the session bar, in one row. "Will close when this finishes…" stays in the top bar.
- **`widgets::action_bar`** becomes `action_bar(ui: &mut Ui, room: &Room, id: &str, add: impl FnOnce(&mut Ui))`.
  - With `room.top_slot` set, it draws `add` in a child `Ui` at that rect and adds no bottom panel.
  - Otherwise it draws `Panel::bottom(id)`, then, when `room.job` is set, `session_bar::job_strip`, so the strip sits directly above the bar.
  - Accounts and Settings, which have no action bar, draw the strip themselves at the bottom of their central panel.
  - `App::layout` no longer draws the strip.
- **Bottom-chrome edge:** `widgets::claim_bottom(ctx: &egui::Context, top: f32)` and `widgets::bottom_chrome(ctx) -> f32`. `set_safe_rect` resets the edge to `safe.bottom()`. The navigation, the action bar and the strip each claim their top. `Toasts::ui` anchors at `bottom_chrome(ctx) - SPACE_S`, which replaces `LIFT`.

- [ ] **Step 1: Write the failing tests.**
  - **`compact_has_bottom_nav_below_the_action_bar`.** At 412×915 on Bank, the Button "Bank" (selected) has its top > the bottom of "+ Add items". No "Bank" control is in the top 120 pt.
  - **`nav_switches_screens_and_shows_ground_short`.** The visible text "Ground" carries the name "Ground items". "Settings" opens Settings, where there is no top bar.
  - **`medium_and_expanded_keep_top_tabs`.** At 1000×720 and 1280×800, the "Swaps" tab's top < 60, and the session bar is on the same row.
  - **`job_strip_sits_above_the_action_bar`.** At 412×915 with a held job, on Bank "Holding…".bottom ≤ "+ Add items".top. On Accounts it is ≤ the nav's top.
  - **`short_medium_moves_the_action_into_the_top_bar`.** At 915×412, "+ New swap" top < 60. Nothing is drawn at the bottom: the list's bottom is ≥ the screen's height − 2.
  - **`toasts_sit_above_the_bottom_chrome`.** At 412×915 on Bank, a pushed toast's frame bottom ≤ "+ Add items".top − SPACE_S.
  - **`chrome_stays_inside_the_insets`.** At 915×412 with `safe_area = [40, 24, 0, 30]` and at 412×915 with `[0, 32, 0, 48]`, the nav, action bar and toast rects lie inside `insets::shrink`.
  - **`session_bar_fits_at_600`.** At 600×800, `overflows` is empty and "Save" is on screen.
  - Update `job_strip_on_every_screen`, `list_clear_of_bar`, `session_bar_fits_the_phone` and `small_targets` (the nav is touch-sized).
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: bottom navigation on the phone; action bar, job strip and toasts placed around it`

### Task 6: Quiet return check; toasts that hold still

This task carries items 2 and 3.

**Files:**
- Modify `ui/accounts/mod.rs` (`check_disk_for`, `poll`, `start`, new `quiet` slot) and `ui/session_bar.rs` (`Toast` id, `Toasts::ui`).
- Tests: `app_session_bar_tests.rs`, `ui/session_bar.rs` tests.

**Interfaces:**
- **The quiet slot:** `AccountsScreen.quiet: Option<Receiver<Job>>`. `check_disk_for(Check::Return)` spawns there (`spawn`, same `Fs` maker) instead of `start`. It still waits (`disk_check_due`) while `!idle()`.
  - `busy()`, `job_label_any()` and `save_blocker()` ignore it.
  - `start()` drops it (`self.quiet = None`), so a Save or any other job supersedes it.
  - `poll` applies its `Job::DiskChecked` only when `job.is_none()`, through the existing handling with its revision guard.
- **Toasts:** `Toast` gets `id: u64` from a counter in `Toasts::push`. `Toasts::ui` draws one `Area(Id::new(("toast", id)))` per toast, `pivot(CENTER_BOTTOM)`, at `y = bottom_chrome − SPACE_S − Σ(heights of newer toasts + SPACE_S)`. The heights come from `ctx.memory(|m| m.area_rect(id))`, which is the toast's own and stable. A toast with no height yet is drawn invisible for its first frame, as egui does for a new Area.

- [ ] **Step 1: Write the failing tests.**
  - **`coming_back_keeps_save_ready`.** Make an edit and `leave_and_come_back` without `wait_idle`. On the first frame after focus returns, "Save" is enabled and "Checking the game's files…" is not shown. After idle, `focus_regain_reloads_unedited_file` still holds.
  - **`save_right_after_coming_back_saves_once`.** Save on the focus-return frame: one backup set, and the game file holds the edit.
  - **`back_works_during_a_quiet_check`.** On Swaps, Back on the focus-return frame goes to Accounts.
  - **`toast_buttons_hold_still_when_an_older_toast_expires`.** Push an Ok toast, then a Failed toast with "Retry" 1 s later. Record the Retry rect on every frame across the Ok toast's expiry: it never changes.
  - **`a_new_toast_pushes_older_ones_up_only`.** The newest toast is at the bottom; older ones move up by its height.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: coming back checks the game's files quietly; toasts hold still when one expires`

### Task 7: Screenshot check and APK

- [ ] **Step 1: Add `adaptive_screenshots`** (ignored, wgpu) to `app_adaptive_tests.rs`. At 412×915, 915×412, 1280×800 and 1536×864 (scale 2.625 on the phone sizes, 1.0 on desktop), it renders:
  - Swaps (list; page or pane; Expanded with a line selected).
  - Bank (inspector on both tabs).
  - Accounts.
  - Ground.
  - A toast over the bottom chrome.
- [ ] **Step 2: Run the ignored screenshot tests:** `cargo test -p bankstander -- --ignored screenshots fit_screenshots accounts_screenshots swap_editor_screenshots bank_screenshots ground_screenshots adaptive_screenshots`. Look at every PNG for:
  - clipped text, or overlap between panes;
  - stretched controls;
  - a navigation cell, bar or toast under an inset;
  - gold used for anything but selection or focus;
  - lost focus rings;
  - empty halves of a desktop window.

  Fix what's found, test-first where it can be tested.
- [ ] **Step 3: Run `cargo test --workspace`, `cargo clippy --workspace --all-targets` and `cargo apk check -p bankstander-android`.**
- [ ] **Step 4: Commit** any fixes: `Editor: adaptive layout fixes from the screenshots`.
- [ ] **Step 5: Build the APK** (controller): `cargo apk build -p bankstander-android --release`.
