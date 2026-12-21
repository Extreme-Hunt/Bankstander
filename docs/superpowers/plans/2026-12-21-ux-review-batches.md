# UI/UX review (fresh look): the six batches — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. One implementer at a time; the tasks are in the user's batch order.

**Goal:** Carry out every finding of the 2026-12-21 UI/UX review that the user approved: the wrong or ambiguous claims and the blocked drag first, then bank and list efficiency, backups and changes clarity, the desktop composition, and a polish pass over the Lows.

**Architecture:** Almost everything is in `crates/bankstander` (egui views, controller, session). One change reaches `crates/osrs-sync`: a backup set records what made it, as an empty marker file named after the reason, created by the same step that marks the set complete (so no extra root command). Pure helpers (edge scroll speed, cell size, labels, date stamps, origin tokens) get unit tests; behaviour gets egui_kittest tests through the existing harnesses (`app_*_tests.rs`).

**Tech Stack:** Rust, egui/eframe 0.35, egui_kittest, AccessKit (desktop), cargo-apk for Android (Java dialogs in `crates/bankstander/java`).

**Spec:** `docs/reviews/2026-12-21-ui-ux-review.md` (summary, priorities, the six batches) and its area reports `docs/reviews/2026-12-21-ui-ux/{bank,swaps-ground,accounts,cross-cutting}.md` (finding IDs B1…, SG-1…, ACC-M1…, ACC-L1…, Cross M1…, L1…). Approved in full by the user on 2026-12-21, with the mockup decisions copied under "Decisions" below.

## Decisions (user-approved mockups, 2026-12-21)

1. **Bank.** Auto-scroll while dragging near the top or bottom edge of the grid's scroll area (and the tag strip's). On touch the drag sprite is drawn above the finger. A tap on an empty cell opens Add items aimed at that cell. The tag header reads "49 / 80" (used / `LAYOUT_ROWS * 8`). Items already in the tag are marked in the add list. Tag rail slots are sized to the grid cell. The "tag is full" refusal clears when the open tag changes.
2. **Swaps.** A line with deposit and withdraw options (e.g. Bird nest) is labelled "Bank · Deposit + Withdraw", shows under both the Deposit and the Withdraw filter, and has one left-click marker per menu group; the file is never rewritten for it. × in the line editor toasts `"Drop" back to the game's order` with Undo. The section "Available" is renamed "Not listed (game's order)" with the note "Options not listed keep the game's order, after these."
3. **Zero results:** `No lines match "q".` + "Clear search" + `+ New swap for "q"`. **Phone list:** one 48 dp read row per line (name, then a summary with the left-click option in gold); a tap opens the editor, which keeps the chips. **Ground** sorted A–Z (display only), a new name scrolled into view. **Names:** a warning on names that match nothing known; duplicates compared without case. **"Start Shift-click swaps"** when `entryswapsalt.dat` is missing.
4. **Session chip.** The profile on its own second line, never cut; the name is cut first. A snapshot or folder session has its own label on line 1 (a `current/` snapshot: "Copy 17 Dec 12:58", the newest write time of its files; another folder: its folder name), line 2 "<account> · not the live game" (or "Folder · not the live game"), WARNING tint, and its menu offers "Back to the live game".
5. **Backups list.** One short local date format, "17 Dec 12:58" (year added when not this year; seconds only where two sets share a minute), everywhere a backup, draft, copy or run time is shown. Each set says what made it ("Before Save", "Back up now", "Before Copy from Test Alt · Work", "Before restore of 17 Dec 12:58"); old sets without the record show nothing there. "same as now" on each file identical to the game's current one. A visible "Restore…" button per set. **Changes sheet:** one line per area naming what changed (Bank tags: tag names; Swaps: line names; Ground items: names), each a link to its screen; Save beside Discard; the sheet is the only confirmation; "changes" and the area labels everywhere.

How the reason is recorded (decided here): an empty marker file `.origin-<token>` inside the set's folder, created in the same step as `.complete` (`Fs::rename_dir`), so the root command count of a backup does not change and the list reads it from the listing it already makes (no extra reads). Tokens: `save`, `back-up-now`, `copy-from-<account key>`, `restore-<YYYY-MM-DD_HH-MM-SSZ>`.

## Global Constraints

- `scripts/check.sh --quick` is the pre-commit hook: never `--no-verify`. Never run `cargo fmt` (the tree is not rustfmt-formatted). `bash scripts/check.sh --strict` at the end of each batch (before main is fast-forwarded).
- After touching Android paths (`android.rs`, `java/`, `bankstander-android`), `cargo apk check -p bankstander-android` with the README's build environment.
- UI checks only through egui_kittest harnesses. Never launch the GUI app, never use OS-level input.
- Never commit Jagex data (game cache, RS fonts, screenshots, `items.json`) or real account ids. Fixtures are "Test Main" (5555555555555555555) and "Test Alt" (12222222222222222222). Swap-line fixtures in tests are synthetic text lines.
- No migration code: old backup sets without an origin marker just show no reason. Nothing renames or rewrites old sets.
- Perf budgets in existing tests still pass unchanged (`bench_bank_grid_5000_items`, `bench_swaps_frame_2000_lines`, the root command counts in `osrs-sync`). A task that must change a number says why in its commit.
- Both layouts: phone (Android, `min_touch()` 48) and desktop (Windows/Linux/macOS). Every new tap target's hit slot ≥ 48 dp on the phone (`widgets::touch_slot` / `touch_rect`). Every new text/fill pair passes AA (4.5:1 text, 3:1 non-text), checked with `theme.rs` colours in a unit test beside `step4_tokens`.
- Copy: "Tap"/"hold" on the phone, "Click"/"right-click" on the desktop (Task 21's helper once it exists); "…" on every command that opens a dialog; "changes", never "edits", in user-facing text.
- README and `sync-folder.md` updated in the task that changes user-visible behaviour they describe.
- RED first: every test is run and seen failing before the fix (lessons: a test written after the fix once passed vacuously).
- Commits: one line describing the change, ending with the session's `Claude-Session:` trailer. Paths below are under `crates/bankstander/src/` unless they start with `crates/` or are repo-root docs.

## Review Focus

1. **A drag released outside the grid after auto-scroll.** The scroll stops when the pointer leaves the edge band or the drag ends, and a release over no cell changes nothing. Test: Task 1 `autoscroll_stops_when_the_drag_ends_outside`.
2. **A mixed bank line with every option of one group hidden.** That group shows no left-click marker, the other group's marker stays, and no "Make left-click" is offered for a hidden option. Test: Task 2 `mixed_line_with_a_hidden_group_marks_only_the_other`.
3. **Two accounts with the same name on both profiles at 360 dp, 125 %, Undo shown.** Line 2 still reads "Personal" / "Work" in full. Test: Task 4 `profile_line_is_never_cut_at_360_125`.
4. **A stale backup temp folder finished by a later backup.** Its origin marker (written before the lost rename) is kept and listed; finishing it creates no second marker. Test: Task 15 `a_finished_stale_set_keeps_its_origin`.
5. **Delete… and Keep backups on a set with an origin marker.** The marker goes with the set and the folder does not count as "other files kept". Test: Task 15 `retention_and_delete_remove_the_origin_marker`.

---

## Batch 1: correctness of claims and the blocked drag (B1, SG-2, ACC-M1, ACC-M2, SG-1)

### Task 1: Auto-scroll the bank grid, the below-row-10 list and the tag strip while dragging (B1)

**Files:**
- Modify: `ui/bank/grid.rs` (`grid`, `strip`, new `edge_scroll`), `ui/bank/mod.rs` (`Drag`, `#[cfg(test)]` accessors)
- Test: `ui/bank/grid.rs` (unit), `app_bank_tests.rs` (kittest)

**Interfaces:**
- Produces: `pub(super) fn edge_scroll(pointer_y: f32, clip: Rect, band: f32, max_speed: f32, dt: f32) -> f32` — the scroll delta for this frame: 0 outside the top/bottom `band`; inside it grows linearly to `max_speed * dt` at (and past) the edge; sign follows `ui.scroll_with_delta` (positive y reveals content above).
- Produces: `const EDGE_SPEED: f32 = 900.0` (pt/s). The band is one grid `step` (the strip: one rail slot).
- Produces: `#[cfg(test)] pub(crate) fn grid_scroll_for_test(&self) -> f32` on `BankView` (the grid ScrollArea's offset).

- [ ] **Step 1: Write the failing tests**
  - `grid::tests::edge_scroll_grows_toward_the_edge`: clip `0..400` in y, band 40, speed 900, dt 0.1: `edge_scroll(200.0, …) == 0.0`; at y 380 the magnitude is 45.0 (half the band) with the sign that scrolls down; at y 400 and 420 it is 90.0; at y 20 it is 45.0 with the opposite sign.
  - `app_bank_tests::bank_drag_autoscrolls_to_row_10_in_landscape`: `bank_harness` at 915×412 with the phone touch flag, open the fixture tag; hold item 0 past `bank_drag_hold`, move to 2 pt above the grid's clip bottom, `run_steps` until `grid_scroll_for_test` stops growing (bounded, ≤ 120 steps), move onto `cell_center_for_test(3, 9)`, release: the item's placement is `(3, 9)`.
  - `app_bank_tests::below_row_10_item_dragged_up_to_row_0`: the existing below-row-10 fixture, at 412×915 with the bank swaps panel open; drag a below-row item to the top edge until scrolled, drop on `(0, 0)`: placed at `(0, 0)`.
  - `app_bank_tests::autoscroll_stops_when_the_drag_ends_outside`: drag to the bottom edge, move the pointer off the window and release: no op committed (`s.dirty()` empty), and the scroll offset is unchanged over the next 10 steps.
  - `app_bank_tests::tag_strip_autoscrolls_while_moving_a_tag`: 20 tags at 412×915; drag tag 0 to the strip's bottom edge until scrolled, drop on the last slot: `tags(h)[19]` is the dragged tag.

- [ ] **Step 2: Run them to see them fail**
  Run: `cargo test -p bankstander edge_scroll autoscroll below_row_10_item_dragged tag_strip_autoscrolls`
  Expected: FAIL (`edge_scroll` not defined; the kittests leave the item where it was).

- [ ] **Step 3: Implement**
  Inside each drag-aware `ScrollArea` closure (grid + below list share one; the strip has its own), when `self.drag` is `Some` with a pointer position: `let d = edge_scroll(p.y, ui.clip_rect(), band, EDGE_SPEED, ui.input(|i| i.stable_dt)); if d != 0.0 { ui.scroll_with_delta(vec2(0.0, d)); ui.ctx().request_repaint(); }`. Grid/item sources use the grid area; `Source::Tag` uses the strip. No change to `finish_drag` or `cell_at` (drops still land only on visible cells).

- [ ] **Step 4: Run the tests and the bank bench**
  Run: `cargo test -p bankstander edge_scroll autoscroll below_row_10 tag_strip bench_bank_grid_5000_items`
  Expected: PASS.

- [ ] **Step 5: Commit**
  `git add crates/bankstander/src/ui/bank crates/bankstander/src/app_bank_tests.rs README.md && git commit -m "Bank: the grid, the below-row-10 list and the tag strip scroll while a drag nears their top or bottom edge, so any item reaches any of the 10 rows in one move"` (README's Bank section gets one sentence on it.)

### Task 2: Mixed bank lines: label, both filters, one left-click per group (SG-2)

**Files:**
- Modify: `swaps_state.rs` (`bank_kind` neighbours, `context_label`, `LineFilter::matches`), `ui/swaps.rs` (`chip_kind`, `option_menu`, `row_name`, editor note), `ui/bank/side.rs` (`is_bank_line` keeps working)
- Test: `swaps_state.rs`, `ui/swaps.rs` unit tests, `app_swaps_tests.rs`

**Interfaces:**
- Produces: `pub fn is_mixed_bank<S: AsRef<str>>(options: &[S]) -> bool` (names both a withdraw and a deposit amount, hidden ones included).
- Produces: `pub fn bank_group(option: &str) -> Option<OptionsKind>` (`Withdraw-*` → `BankWithdraw`, `Deposit-*` → `BankDeposit`, else `None`; a leading `-` ignored).
- Changes: `chip_kind(options, o)` — on a mixed line, `LeftClick` for the first non-hidden option of each group (withdraw and deposit), `Normal` for others; unchanged for every other line.
- Changes: `context_label(c, kind)` gains the mixed case via a new `pub fn line_context(l: &SwapLine, index: Option<&MenuIndex>) -> &'static str` that returns `"Bank \u{b7} Deposit + Withdraw"` for a mixed line and `context_label(..)` otherwise; every caller that labels a *line* uses `line_context`.
- Changes: `LineFilter::Deposit` matches a mixed line too (`Withdraw` already does, as `of_line` says withdraw).

- [ ] **Step 1: Write the failing tests**
  - `swaps_state::tests::mixed_bank_lines`: `is_mixed_bank(&["Deposit-All","Deposit-1","Withdraw-14","Withdraw-All"])`; not for `["Withdraw-1","Placeholder"]`; `line_context` of `Bird nest,Deposit-All,Deposit-1,Withdraw-14,Withdraw-All` is `"Bank · Deposit + Withdraw"`; `SwapsState { category: Some(LineFilter::Deposit), .. }.visible(..)` and `Withdraw` both include it.
  - `swaps::tests::mixed_line_marks_one_left_click_per_group`: for those options `chip_kind` is `[LeftClick, Normal, LeftClick, Normal]`.
  - `swaps::tests::mixed_line_with_a_hidden_group_marks_only_the_other`: `["-Deposit-All","-Deposit-1","Withdraw-14"]` → `[Hidden, Hidden, LeftClick]`; `option_menu(&opts, 0)` has no "Make left-click".
  - `app_swaps_tests::mixed_bank_line_reads_as_both`: a fixture file with the Bird nest line; the dense row's accessible name contains `"Bank · Deposit + Withdraw"` and `"Deposit-All, left-click"` and `"Withdraw-14, left-click"`; the line editor shows the note "This line orders both bank menus; each has its own left-click."; after the frame the session is not dirty.

- [ ] **Step 2: Run them to see them fail** — `cargo test -p bankstander mixed_` → FAIL.
- [ ] **Step 3: Implement** the interfaces above; `row_name` lists both left-clicks ("Deposit-All and Withdraw-14 first"). The editor's left-click note uses the mixed sentence above for a mixed line.
- [ ] **Step 4: Run** `cargo test -p bankstander swaps` → PASS.
- [ ] **Step 5: Commit** (README Swaps section: one line on mixed bank lines) — "Swaps: a bank line with both deposit and withdraw options reads "Bank · Deposit + Withdraw", shows under both filters and marks the left-click of each menu; the file is untouched".

### Task 3: Say what × does in the line editor (SG-1)

**Files:**
- Modify: `ui/swaps.rs` (`LineEditor::show` "Available" heading at ~1134, the note in `editor_with`), `swaps_state.rs` (`Edit::snack` for `Remove`), `ui/widgets/chip.rs:178` (accessible name of ×)
- Test: `swaps_state.rs`, `app_swaps_tests.rs`

**Interfaces:**
- Changes: the snack of `Edit::Remove { .. }` is `"{o}" back to the game's order` (bare option, straight quotes as written), still with Undo. `Edit::Delete` keeps `Removed "{name}"`.
- Changes: the section heading text is `"Not listed (game's order)"`; directly under the option rows the muted note `"Options not listed keep the game's order, after these."`.
- Changes: the × accessible name becomes `"Back to the game's order {o}"` (was `"Remove {o}"`); the bank panel's line editor shares it.

- [ ] **Step 1: Write the failing tests**
  - `swaps_state::tests::unlisting_an_option_says_where_it_goes`: snack of `Edit::Remove { line: 0, opt: 1 }` on `Lobster,Eat,Drop` is `"\"Drop\" back to the game's order"`.
  - `app_swaps_tests::line_editor_explains_unlisted_options`: open a line's editor; `get_by_label("Not listed (game's order)")` and the note exist; no node labelled `"Available"`; activate `"Back to the game's order Drop"`; the toast reads `"Drop" back to the game's order` and its Undo restores the line.
  - Update the existing tests that look for `"Available"` / `"Remove {o}"` (grep both in `app_swaps_tests.rs`, `app_bank_tests.rs`, `app_visual_tests.rs`).
- [ ] **Step 2: Run** `cargo test -p bankstander unlisting line_editor_explains` → FAIL.
- [ ] **Step 3: Implement** the three wording changes; the New swap form's sentence (`swaps.rs:963`) becomes the same note text so both read alike.
- [ ] **Step 4: Run** `cargo test -p bankstander swaps bank` → PASS.
- [ ] **Step 5: Commit** (README: the editor wording) — "Swaps line editor: × puts an option back in the game's order and says so…".

### Task 4: Account chip on two lines; the profile is never cut (ACC-M1)

**Files:**
- Modify: `ui/session_bar.rs` (`Bar`, `account_chip`, `bar`, `chip_text`), `controller/mod.rs` (`open_label` → `open_chip`), `app.rs:891` (building `Bar`), `ui/layout.rs` (`note_session_bar` input stays the chip's uncut width)
- Test: `app_session_bar_tests.rs`

**Interfaces:**
- Produces in `ui/session_bar.rs`: `pub(crate) struct ChipLabel { pub name: String, pub place: String, pub live: bool }` and `impl ChipLabel { pub(crate) fn read_as(&self) -> String }` (`"{name} · {place}"`, the accessible name).
- Changes: `Bar.account: &'a str` → `Bar.account: &'a ChipLabel`; "No account open" is `ChipLabel { name: "No account open", place: String::new(), live: true }` (one line).
- Produces in `Controller`: `pub(crate) fn open_chip(&self, ws: &Option<Workspace>) -> ChipLabel` (live game: `name = accounts.short(a)`, `place = place_label(a.place)`); `open_label` stays for dialogs and is `open_chip(..).read_as()`.
- Chip drawing: line 1 the name (Body, cut with "…" to the room left after the arrow), line 2 the place (Small, never cut: its width is reserved first), the arrow beside line 1; painted height `painted_h(CONTROL_S, two lines)` inside the 48 dp slot.

- [ ] **Step 1: Write the failing tests**
  - `app_session_bar_tests::profile_line_is_never_cut_at_360_125`: harness 360×800 at Interface 125 %, open Test Main on u0 with one edit (Undo shown); the chip's node is read `"Test Main · Personal"`; the painted line-2 galley text (via `widgets::painted_for_test` or a `#[cfg(test)]` record of the chip's two texts) is exactly `"Personal"`; line 1 ends with "…" only if it is cut.
  - `app_session_bar_tests::two_profiles_differ_in_the_chip`: the same account open on u0 then u10 at 360 dp: line 2 `"Personal"` vs `"Work"`.
  - `app_session_bar_tests::chip_fits_the_bar_at_desktop`: 1280×800: the chip rect height ≤ `min_touch()` and the bar stays one row (`layout::one_row_top_bar` true as before).
- [ ] **Step 2: Run** `cargo test -p bankstander profile_line two_profiles chip_fits` → FAIL.
- [ ] **Step 3: Implement** the interfaces; the menu's entries (`others`) stay one-line `read_as` strings.
- [ ] **Step 4: Run** `cargo test -p bankstander session_bar adaptive layout` → PASS (update pinned chip widths in `app_adaptive_tests.rs` only where the two-line chip is narrower, saying so in the commit).
- [ ] **Step 5: Commit** — "Session bar: the account chip shows the profile on its own line, never cut; only the name is shortened".

### Task 5: Non-live sessions say so: own label, card marker, details, "Back to the live game" (ACC-M2)

**Files:**
- Modify: `controller/mod.rs` (`open_chip`, `describe`), `controller/ops.rs` (open job records the copy's time), `controller/accounts.rs` (`describe_folder` reuse), `ui/session_bar.rs` (WARNING tint, menu entry), `ui/accounts/mod.rs` (`card`, `details`), `app.rs` (menu tap handling), `session.rs` or the `Workspace` struct (new field)
- Test: `app_session_bar_tests.rs`, `app_accounts_home_tests.rs`

**Interfaces:**
- Produces: `Workspace.copy_at: Option<chrono::DateTime<chrono::Utc>>` — for a `SaveTarget::Folder` session, the newest `modified` of its game files, read by the open job (`Fs::stat_many`, already one batched call), `None` otherwise.
- Changes: `open_chip` for a non-live session: `ChipLabel { name, place, live: false }` with
  - a `current/` snapshot of account `a` (`is_current_of`): `name = "Copy " + when_stamp(copy_at)` (or `"Copy"` when unknown), `place = "{label(a)} · not the live game"`;
  - any other folder: `name` = the folder's last path component + "/", `place = "Folder · not the live game"`.
- Produces: `BarTap::BackToLive` — the chip's menu, for a non-live session, starts with the entry "Back to the live game"; `app.rs` opens the snapshot's account (`ui::accounts::open_account`, which asks about unsaved changes first) or, for a plain folder, closes the session the same way the existing close path does (`ctl` close with the unsaved-changes question).
- Changes: the card of the account whose copy is open shows `"copy open"` in MUTED (no gold edge); `details` with a non-live session says `"Open: Copy 17 Dec 12:58 (not the live game)."` plus a "Back to the live game" button, instead of "No account open…".
- `when_stamp` comes from Task 16; until then use it as declared there (implement Task 16's `when_stamp` first in this task if Task 16 is not yet done, in `controller/toasts.rs`, with its unit test).

- [ ] **Step 1: Write the failing tests**
  - `app_session_bar_tests::snapshot_session_has_its_own_chip`: the fixture session that is a `current/` copy of Test Main: chip read as `"Copy 17 Dec 12:58 · Test Main · Personal · not the live game"` (fixture file times set with `filetime`-style helpers already used in `app_accounts_tests.rs`, or the test clock); line 2 is painted in `theme::WARNING`.
  - `app_session_bar_tests::back_to_the_live_game_opens_the_account`: choose that entry: the session's source becomes `SaveTarget::Game(test_main)`; with an unsaved change, the existing switch question appears first.
  - `app_accounts_home_tests::copy_open_marks_its_card`: Accounts at 1920×1080 with the snapshot open: Test Main's card has "copy open" and no "editing"; details read "Open: Copy …".
  - `app_session_bar_tests::folder_session_names_its_folder`: a session opened with Open folder… on `tmp/mine/`: chip line 1 `"mine/"`, line 2 `"Folder · not the live game"`.
- [ ] **Step 2: Run** `cargo test -p bankstander snapshot_session back_to_the_live copy_open_marks folder_session_names` → FAIL.
- [ ] **Step 3: Implement** the interfaces. "Saved" vs "Saved to the game" toasts unchanged.
- [ ] **Step 4: Run** `cargo test -p bankstander accounts session_bar drafts` → PASS.
- [ ] **Step 5: Commit** (README "Accounts" and "Open folder…" paragraphs: what the chip says for a copy or folder) — "A copy or folder session is named as one…".

**End of batch 1:** `bash scripts/check.sh --strict` → all passed.

---

## Batch 2: bank efficiency (B3, B4, B5, B7, B8)

### Task 6: Refusals clear on tag change; "used / 80" count; a full tag says so up front (B3, B4 count)

**Files:**
- Modify: `ui/bank/mod.rs` (`ui` where `s.open != i`, `add_bar`, `commit`), `ui/bank/grid.rs` (`grid` header and error line), `ui/bank/side.rs` (`find_ui`, `add_dialog` title), `bank_state.rs` (`FULL` text kept)
- Test: `ui/bank/mod.rs` unit tests, `app_bank_tests.rs`

**Interfaces:**
- Produces: `pub(super) fn used_label(used: usize) -> String` → `"49 / 80"` (`80 = LAYOUT_ROWS * GRID_COLS`; `used` counts items in rows 0–9). Replaces `count_label(n, "item")` in the header; the accessible name is `"49 of 80 cells used"`.
- Changes: opening another tag sets `self.error = None`; so does a change of the add dialog's or the inspector's query.
- Changes: the refusal `Refusal::Full` is drawn in `theme::WARNING` (other refusals stay DANGER); on Expanded it is drawn under the inspector's search field instead of above the grid.
- Changes: the add dialog title is `"Add items to {tag} · {n} free"`; when the tag is full the dialog still opens, with the hint replaced by `bank_state::FULL`.

- [ ] **Step 1: Write the failing tests**
  - `bank::tests::used_label_counts_the_games_cells`: `used_label(49) == "49 / 80"`, `used_label(80) == "80 / 80"`.
  - `app_bank_tests::full_refusal_clears_on_tag_change`: fill tag A (80 items), add → refusal shown; tap tag B: no node labelled `bank_state::FULL`.
  - `app_bank_tests::full_refusal_is_a_warning`: its label's colour (from `painted_for_test`/galley colour record) is `theme::WARNING`.
  - `app_bank_tests::header_shows_used_of_80` and `add_dialog_title_says_free_cells` (`"Add items to farming · 31 free"`), `add_dialog_on_a_full_tag_says_so_first`.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p bankstander bank` → PASS.
- [ ] **Step 5: Commit** (README Bank: "49 / 80") — "Bank: the header counts used cells of the game's 80…".

### Task 7: Items already in the tag are marked in the add list, and stay addable (B4 rest)

**Files:**
- Modify: `ui/bank/side.rs` (`add_dialog`, `find_ui`), `ui/bank/mod.rs` (`added` field goes), `add_dialog.rs` (`AddRow.ticked` doc)
- Test: `app_bank_tests.rs`

**Interfaces:**
- Changes: in both the phone/modal dialog and the desktop inspector, `AddRow.ticked` = "already in the open tag" (`tag.items.iter().any(|it| it.id == id)`), refreshed after each add. A tap on a ticked row adds another copy (`Op::AddItem`), as Duplicate does. `BankView.added` is removed. The Java dialog already draws `ticked` as ✓ and leaves taps to Rust: no Java change.
- `AddRow.ticked` doc: "Marked with a ✓: already there (the bank: in the open tag; Ground: already hidden)".

- [ ] **Step 1: Write the failing tests**
  - `app_bank_tests::add_dialog_marks_items_in_the_tag`: open "+ Add items", type "secateurs": the Magic secateurs row is selected (ticked) because the fixture tag has it; Rake is not.
  - `app_bank_tests::a_ticked_row_adds_a_copy`: tap the ticked row in the inspector (1280×800) and in the dialog: the tag holds one more `MAGIC_SECATEURS`.
- [ ] **Step 2–4:** run (FAIL) → implement → `cargo test -p bankstander bank add_dialog` (PASS).
- [ ] **Step 5: Commit** (README) — "Add items marks the items the tag already has, on the phone as on the desktop; a tap adds another copy".

### Task 8: Tap an empty cell to add there; new and duplicated items scroll into view (B5, B13)

**Files:**
- Modify: `ui/bank/grid.rs` (empty-cell painting loop in `grid`), `ui/bank/mod.rs` (`commit`, new `add_at` state), `ui/bank/side.rs` (`add_dialog`, `find_ui`)
- Test: `app_bank_tests.rs`

**Interfaces:**
- Produces: `BankView.add_at: Option<(i32, i32)>` — the cell the next pick goes to. An empty cell in rows 0–9 is a `Sense::click()` widget named `"Add to row {r+1}, column {c+1}"` (hit area = the cell grown by `GAP/2`, as items). A tap (not while read only) sets `add_at` and opens the add dialog titled `"Add to row {r+1}, col {c+1} of {tag} · {n} free"`; on Expanded it focuses the inspector search (`focus_search`) with the same target shown under the field.
- Changes: a pick while `add_at` is `Some(cell)` commits `Op::AddItemAt(id, c, r)`; later picks in the same dialog go to the next free cell after it in reading order (`BankState::next_free_after(c, r) -> Option<(i32, i32)>`, new in `bank_state.rs`, falling back to `first_free_cell`).
- Changes: after an add or a duplicate, the grid scrolls the new item's cell into view (`ui.scroll_to_rect(cell, None)` on the next frame, via `BankView.reveal: Option<usize>`).

- [ ] **Step 1: Write the failing tests**
  - `bank_state::tests::next_free_after_reads_on_in_row_order`.
  - `app_bank_tests::tap_empty_cell_adds_there`: tap empty `(5, 3)`, pick Rake: Rake at `(5, 3)`; pick Spade: Spade at the next free cell after it.
  - `app_bank_tests::empty_cell_is_named_and_touch_sized` (phone flag): the node `"Add to row 4, column 6"` exists and its rect is the cell's hit rect.
  - `app_bank_tests::duplicate_scrolls_to_the_copy`: landscape 915×412, first free cell in row 9: after Duplicate, `cell_rect_for_test(c, 9)` lies inside the grid clip.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander bank bench_bank_grid_5000_items` PASS (the empty-cell widgets are only built for rows in view, so the bench budget holds).
- [ ] **Step 5: Commit** (README Bank) — "Bank: tap an empty cell to add items there…".

### Task 9: On touch the dragged sprite sits above the finger; tag rail slots are the grid's cell size (B7, B8, B14)

**Files:**
- Modify: `ui/bank/grid.rs` (`drag_overlay`, `strip`, the `step` computation), `ui/bank/mod.rs` (`Panel::left("bank-tags").exact_size`)
- Test: `ui/bank/grid.rs` unit, `app_bank_tests.rs`, `app_layout_tests.rs`

**Interfaces:**
- Produces: `pub(super) fn drag_sprite_rect(p: Pos2, size: f32, touch: bool) -> Rect` — centred on `p` on the desktop; on touch, its bottom edge `SPACE_S` above `p` (sprite fully above the finger). The target cell keeps its gold edge.
- Produces: `pub(super) fn cell_step(width: f32, touch: bool) -> f32` for the CentralPanel + rail together: `step = floor((width - 2·SPACE_S - 2·FRAME + GAP) / (GRID_COLS + 1))` clamped `20..=80`; the rail slot `rail_side(step) = (step - GAP).max(RAIL_MIN)` with `const RAIL_MIN: f32 = 40.0` on touch, `28.0` on desktop; the rail panel width = `rail_side + 2·SPACE_S`. The grid then lays out with that `step` (Task 19 later adds a height cap).
- Changes: rail sprites use the grid's 2× rule when the slot is ≥ 72 px (B14).

- [ ] **Step 1: Write the failing tests**
  - `grid::tests::drag_sprite_is_above_the_finger_on_touch` (rect.bottom() < p.y) and `…centred_on_desktop`.
  - `grid::tests::cell_step_shares_the_width_with_the_rail`: at 412 − insets on touch the rail slot is ≥ 40 and the grid cells are larger than today's 38.
  - `app_bank_tests::rail_slot_matches_the_cell`: at 412×915 the first tag slot's rect width equals `cell_rect_for_test(0,0).width()` (±1) or 40, whichever is larger.
  - `app_layout_tests`: update pinned rail/grid sizes, naming the change in the commit.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander bank layout adaptive` PASS.
- [ ] **Step 5: Commit** — "Bank on the phone: the lifted item shows above the finger; tag slots are cell-sized, giving the grid the width".

**End of batch 2:** `bash scripts/check.sh --strict`.

---

## Batch 3: Swaps and Ground lists (SG-3 to SG-8)

### Task 10: Zero results and an empty file (SG-3)

**Files:**
- Modify: `ui/swaps.rs` (`chips`, `dense`, `header`), `swaps_state.rs` (`SwapsState`)
- Test: `app_swaps_tests.rs`

**Interfaces:**
- Produces: `pub(crate) fn no_match_text(query: &str, filter: Option<LineFilter>) -> String` — `No lines match "zzzz".`, with ` in Withdraw` before the full stop when a filter is set; an empty query with a filter: `No lines in Withdraw.`
- Changes: when `visible` is empty: that text (Body, LABEL ink), then "Clear search" (clears the filter text; "Show all" when only a category filters) and, when the query is non-empty, `+ New swap for "zzzz"` (opens New swap with the name field holding the query). An empty file: "No swaps yet." and "+ New swap".
- Changes: the search placeholder becomes "Search names" (SG-9).

- [ ] **Step 1: Failing tests**: `swaps_state::tests::no_match_text_names_query_and_filter`; `app_swaps_tests::zero_results_offers_clear_and_new_swap` (type "zzzz": the three nodes exist; `+ New swap for "zzzz"` opens the form with name "zzzz"); `app_swaps_tests::empty_file_says_no_swaps_yet`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander swaps` PASS.
- [ ] **Step 5: Commit** — "Swaps: a search with no results says so and offers Clear search and + New swap for it…".

### Task 11: Phone list: one 48 dp read row per line; the editor keeps the chips (SG-8)

**Files:**
- Modify: `ui/swaps.rs` (`chips` → compact rows, `LineEditor::line` used only on Medium and in the bank panel, `line_key` cache), `ui/widgets/` (no new widget unless needed)
- Test: `app_swaps_tests.rs`, `app_adaptive_tests.rs`, `ui/swaps.rs` bench

**Interfaces:**
- Produces: `fn read_row(&mut self, ui: &mut Ui, l: &SwapLine, i: usize, menus: Option<&MenuIndex>, sprites: &mut RowIcons) -> egui::Response` — one `min_touch()`-tall slot: sprite, name (cut first after the context per SG-10), and below it one line of options in the game face: left-click option(s) in `GOLD_INK`, others MUTED, hidden ones struck through, cut with "…". The whole row is one button named by `row_name(l, context)`; a tap opens the editor page; hold opens the line menu (unchanged entries). No chip drag in the list (reorder lives in the editor).
- On Compact only. Medium keeps today's cards; the desktop dense list is unchanged. In landscape Compact the row width is capped at `READABLE_W`.

- [ ] **Step 1: Failing tests**: `app_swaps_tests::phone_list_is_one_row_per_line` (412×915: 150-line fixture → each row's rect height == 48, at least 14 rows on the first screen); `phone_row_tap_opens_the_editor_with_chips`; `phone_row_shows_left_click_in_gold` (galley colour record); keep `bench_swaps_frame_2000_lines` within budget.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander swaps adaptive bench_swaps_frame_2000_lines` PASS. Update `app_visual_tests` pinned card sizes on Compact, naming them.
- [ ] **Step 5: Commit** (README Swaps on the phone) — "Swaps on the phone: one row per line…".

### Task 12: Names: warn on unknown names, Ground's exact/wildcard rows, case-insensitive duplicates (SG-4, SG-6)

**Files:**
- Modify: `ui/swaps.rs` (`NewSwap::ui` name field area), `swaps_state.rs` (new helper), `ui/ground.rs` (`add_dialog`), `ground_state.rs` (`add_ground_item`)
- Test: `swaps_state.rs`, `ground_state.rs`, `app_swaps_tests.rs`, `app_ground_tests.rs`

**Interfaces:**
- Produces: `pub fn known_name(index: Option<&MenuIndex>, db: &ItemDb, name: &str) -> bool` — an item (db or menus), NPC or object of that name, any case. With no menu index loaded it returns true when the item list knows it, and the warning is not shown when neither list is loaded.
- Changes (New swap): an unknown picked/typed name shows, in WARNING under the field, `Not a known item, NPC or object: check the spelling.`; Add stays enabled.
- Changes (Ground add dialog): item matches first; then `Hide exactly "ranarr"` (only when no item matches the text exactly, any case) and `Hide all containing "ranarr" (*ranarr*)`; the exact row carries the same warning text as its secondary line when unknown.
- Changes: `add_ground_item` refuses a name equal to a hidden one ignoring case (`"{name} is already hidden."` names the existing spelling); the dialog's ✓ uses the same comparison.

- [ ] **Step 1: Failing tests**: `swaps_state::tests::known_name_checks_items_npcs_and_objects`; `ground_state::tests::duplicates_ignore_case` (`gold ring` after `Gold ring` → Err "Gold ring is already hidden."); `app_ground_tests::add_dialog_puts_items_before_the_typed_name` (rows order: item names, then `Hide exactly "ranarr"`, then `Hide all containing "ranarr" (*ranarr*)`; tapping the last adds `*ranarr*`); `app_swaps_tests::unknown_name_warns_in_new_swap` ("Bankerz" → warning visible, "Banker" with the fixture index → none).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander swaps ground` PASS.
- [ ] **Step 5: Commit** (README Ground: exact vs `*…*`) — "Names: New swap and Ground warn on a name the game doesn't know…".

### Task 13: Ground A–Z, one reading order, the new name scrolled into view (SG-7)

**Files:** Modify `ui/ground.rs` (`ui`, `columns`, `row`); Test `app_ground_tests.rs`.

**Interfaces:**
- Produces: `fn display_order(hidden: &[String]) -> Vec<usize>` — indices sorted by `to_lowercase()` then original; the file order is untouched (`Op::Remove(i)` still uses file indices).
- Changes: at Expanded, columns fill top to bottom (column-major over `display_order`). After an add, `GroundView.reveal: Option<String>` scrolls that name's row into view on the next frame and gives it the selected fill for 1.5 s (`ctx.request_repaint_after`).

- [ ] **Step 1: Failing tests**: `ground::tests::display_order_is_a_to_z`; `app_ground_tests::names_read_down_the_columns` (1920×1080: the second name in A–Z order is directly below the first); `app_ground_tests::added_name_is_scrolled_into_view` (97-name fixture, add "Zombie axe": its row rect intersects the list clip); `app_ground_tests::file_order_is_kept` (saved bytes unchanged in order after an add except the appended name).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander ground` PASS.
- [ ] **Step 5: Commit** (README) — "Ground items: names A–Z, read down the columns; a new name is shown where it lands".

### Task 14: "Start Shift-click swaps" when entryswapsalt.dat is missing (SG-5)

**Files:**
- Modify: `session.rs` (new method; `dirty`/`unsaved` rule), `ui/swaps.rs` (`ui`'s `Parsed::Missing` branch, `problem`)
- Test: `session.rs` unit tests, `app_swaps_tests.rs`, `app_accounts_tests.rs` (save writes the new file)

**Interfaces:**
- Produces: `pub fn start_swaps_alt(&mut self) -> bool` on `Session` — when `swaps_alt` is `Parsed::Missing` and the account's `entryswaps.dat` is `Parsed::Ok` with header `SwapFile::VERSION`, sets `swaps_alt = Parsed::Ok(SwapFile { header: SwapFile::VERSION.into(), lines: vec![] })` and returns true; otherwise false.
- Changes: a swaps file whose original was missing and which still has no lines is not dirty (nothing to save); once it has a line, Save creates `entryswapsalt.dat` (the backup step already skips missing files). Discard or reload returns it to Missing.
- Changes (UI): the Missing tab shows "This account has no Shift-click swaps yet." and a primary "Start Shift-click swaps" that calls `start_swaps_alt` and opens New swap. When it returns false: "This account has no Shift-click swaps yet. Set one in the game first, then come back." with no button.

- [ ] **Step 1: Failing tests**: `session::tests::started_alt_file_is_clean_until_it_has_a_line`; `app_swaps_tests::start_shift_click_swaps_then_save_creates_the_file` (the fixture account without `entryswapsalt.dat`; add one line; Save; the game folder now has `entryswapsalt.dat` whose bytes parse to that line); `app_swaps_tests::missing_alt_with_unknown_version_explains`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander swaps session save` PASS.
- [ ] **Step 5: Commit** (README Shift-click swaps; `sync-folder.md` if it lists which files a save may create) — "Shift-click swaps can be started from the app when the account has none".

**End of batch 3:** `bash scripts/check.sh --strict`.

---

## Batch 4: Backups and changes clarity (ACC-M3, ACC-M4, ACC-M6, ACC-L2)

### Task 15: Each backup set records what made it (osrs-sync)

**Files:**
- Modify: `crates/osrs-sync/src/fs.rs` (`Fs::rename_dir`, `LocalFs`, test fakes, new consts), `crates/osrs-sync/src/rootfs.rs` (`rename_dir_script`, `RootFs::rename_dir`), `crates/osrs-sync/src/backup.rs` (`Origin`, `write_set`, `settle_stale_temps`, `take_snapshot`, `backup_files`, `grouped`, `BackupSet`), `crates/osrs-sync/src/ops.rs` (callers pass the origin; forwarding test `Fs` impls), `crates/osrs-sync/src/retention.rs`, `crates/osrs-sync/src/delete.rs` (`set_file`), `crates/osrs-sync/src/cache.rs` (its `Fs` impl), `crates/osrs-sync/src/lib.rs` (exports), `crates/bankstander/src/settings.rs:1289` (forwarding impl)
- Test: the same files' test modules; `sync-folder.md`

**Interfaces:**
- Produces in `backup.rs`: `#[derive(Debug, Clone, PartialEq, Eq)] pub enum Origin { Save, BackUpNow, CopyFrom(AccountId), Restore(DateTime<Utc>) }` with `pub fn token(&self) -> String` (`save`, `back-up-now`, `copy-from-<a.key()>`, `restore-<folder_name(at, 1)>`) and `pub fn parse(token: &str) -> Option<Origin>`; tokens only use `[A-Za-z0-9_-]` and are ≤ 64 bytes (asserted in `token`).
- Produces in `fs.rs`: `pub const ORIGIN_PREFIX: &str = ".origin-";`.
- Changes: `fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()>` — in the same step as the `.complete` mark (and before the rename), creates the empty file `from/.origin-<origin>` (refusing a symlink there, as for the mark). In the root script: `: > {o}` inside the same `( umask 077; … )`; the root command count of a backup is unchanged.
- Changes: `take_snapshot(fs, base, dir, now, origin: &Origin)` and `backup_files(…, origin: &Origin)` pass `Some(origin.token())`; `settle_stale_temps` passes `None` (a stale set already holds its marker).
- Changes: `BackupSet` gains `pub origin: Option<Origin>` (from a kid named `.origin-<token>` that parses; else `None`). Retention deletes it with `.complete`; `delete::set_file` counts `.origin-*` as the app's own file.
- Callers in `ops.rs`: Save → `Origin::Save`; "Back up now" → `BackUpNow`; Copy (backing up each target) → `CopyFrom(from)`; Restore (backing up the game first) → `Restore(set.at)`.

- [ ] **Step 1: Failing tests**
  - `backup::tests::origin_tokens_round_trip` (all four; `Origin::parse("copy-from-u0-5555555555555555555")`; `parse("x y")` is None).
  - `backup::tests::a_set_lists_its_origin` (LocalFs on a temp dir and the in-memory fake): a set written with `Origin::Save` lists `origin == Some(Save)`; a set without the marker lists `None`.
  - `backup::tests::a_finished_stale_set_keeps_its_origin` (a stale temp with `.complete` and `.origin-save`: after settling, the set lists `Some(Save)` and holds exactly one `.origin-*`).
  - `rootfs::tests::rename_dir_script_marks_the_origin_in_the_same_command` (the script contains `.origin-save` before `mv`, and the command count in the existing backup budget test is unchanged); `rootfs` script tests under `--strict` (POSIX sh) run it for real.
  - `retention::tests::retention_and_delete_remove_the_origin_marker` and `delete::tests::origin_marker_is_the_apps_own` (the set folder goes, nothing is "kept").
- [ ] **Step 2: Run** `cargo test -p osrs-sync origin` → FAIL.
- [ ] **Step 3: Implement** the interfaces; every forwarding `Fs` impl passes the argument through.
- [ ] **Step 4: Run** `cargo test --workspace` → PASS (root command budgets unchanged).
- [ ] **Step 5: Commit** (`sync-folder.md`: the marker file in the set layout; README backups paragraph) — "Backups: each set records what made it (Save, Back up now, Copy from, Restore) as a marker made in the same step as .complete…".

### Task 16: One date format; Backups rows say what made them, "same as now", and "Restore…" (ACC-M3, ACC-L2)

**Files:**
- Modify: `controller/toasts.rs` (`when_stamp`; `backed_up_text`, save toast), `controller/prompts.rs` (`BackupRow`, `BackupsDialog::new`, `set_time`, `backups_summary`, draft prompt time, `copy_source_line`), `controller/jobs.rs` or wherever the Backups list job runs (`collapse_same_state` neighbour), `ui/accounts/dialogs.rs:70-151` (rows), `ui/accounts/mod.rs` (`last_backup`), `ui/settings.rs` (Results run headers)
- Test: `controller/toasts.rs`, `controller/prompts.rs`, `ui/accounts/mod.rs` unit tests, `app_backups_tests.rs`, `app_versions_tests.rs`/`app_drafts_tests.rs` where times are pinned

**Interfaces:**
- Produces: `pub(crate) fn when_stamp<Tz: TimeZone>(at: DateTime<Utc>, now: DateTime<Utc>, tz: &Tz, seconds: bool) -> String` → `"17 Dec 12:58"`, `"17 Dec 2025 12:58"` when not this year, `"17 Dec 12:58:04"` with `seconds`. `short_when` is removed once no caller is left.
- Changes: `BackupRow { time: String, origin: Option<String>, files: Vec<String>, same: Vec<bool> }`; `origin` worded: `Save` → "Before Save", `BackUpNow` → "Back up now", `CopyFrom(a)` → "Before Copy from {accounts.label(a)}", `Restore(at)` → "Before restore of {when_stamp(at)}". Seconds are shown only on rows whose minute another row shares; round > 1 keeps " (2)".
- Produces: `pub(super) fn same_as_now(fs: &dyn Fs, current: &[(FileKind, Vec<u8>)], sets: &[BackupSet]) -> Vec<Vec<bool>>` — run in the job that lists the sets; the account's current game files are read once; a backup file is read only when its size equals the current file's; only the newest `SAME_CHECK_SETS = 20` sets are compared (older rows show nothing).
- Changes (UI): each row: line 1 `"{time} · {origin}"` (or just the time), then the files with ` · same as now` where true, and a "Restore…" button at the row's right named `"Restore from {time}…"`; the muted "Tap a time…" line goes.
- Changes: card "Last backup 17 Dec 21:40"; "Already backed up (same as 17 Dec 21:40)"; Delete dialog range `"1 backup, 5 Dec 11:00"` (one time) / `"30 backups, 5 Dec 11:00 … 17 Dec 12:58"`; draft prompt and copy source line ("From the phone's copy, last synced 17 Dec 21:40") and Results run headers all use `when_stamp`.

- [ ] **Step 1: Failing tests**: `toasts::tests::when_stamp_forms` (today, other day, other year, seconds); `prompts::tests::rows_add_seconds_only_within_a_minute`; `prompts::tests::origin_is_worded` (four cases + None); `prompts::tests::same_as_now_reads_only_equal_sizes` (a counting fake `Fs`: reads ≤ 3 + equal-size files); `app_backups_tests::backups_rows_show_origin_and_same_as_now` (Back up now, then open the list: row 1 reads "… · Back up now", each file "· same as now"; a "Restore from …" button opens the restore dialog); update the pinned times in existing tests (`last_backup_says_…`, `copy_source_line` test, delete summary tests).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander backups accounts drafts versions toasts prompts` PASS.
- [ ] **Step 5: Commit** (README Backups) — "Backups list: one date format, what made each set, which files equal the game's now, and a Restore… button".

### Task 17: The changes sheet reviews changes by area; Save beside Discard; one vocabulary (ACC-M4, ACC-M6)

**Files:**
- Modify: `session.rs` (new method), `ui/session_bar.rs` (`change_sheet`), `app.rs` (`change_sheet`, area → screen), `controller/save.rs` (`ask_discard`), `controller/prompts.rs` (`discard_confirm` removed or unused; switch-account, draft prompt, copy confirm, restore unsaved line worded by area)
- Test: `session.rs`, `app_session_bar_tests.rs`, `app_accounts_tests.rs`, `app_drafts_tests.rs`

**Interfaces:**
- Produces: `pub fn changes_named_by_area(&self) -> Vec<(Area, usize, Vec<String>)>` on `Session` — for each area of `changes_by_area`, the names that differ from the file as read: Bank tags → tag names (added, removed or changed), Swaps / Shift-click swaps → line names, Ground items → names added or removed; at most 5 names, then "…".
- Produces: `pub(crate) enum SheetTap { Save, Discard, Go(Area), Close }`; `change_sheet(ctx, areas: &[(Area, usize, Vec<String>)], blocker: Option<&str>, can_save: bool, can_discard: bool) -> Option<SheetTap>` — one line per area, `"Bank tags: 2 changes (farming, pvm)"`, each a link button; buttons Save (primary, disabled with `blocker` shown), Discard (red), Cancel.
- Changes: `SheetTap::Discard` discards at once (the sheet was the confirmation; `discard_confirm` goes); `Go(area)` closes the sheet and shows Bank / Swaps (alt false) / Swaps (alt true) / Ground; `Save` = `ctl.save_now`.
- Produces: `pub(crate) fn unsaved_areas(s: &Session) -> String` — `"Swaps and Bank tags"`; every question about unsaved changes (switch account: "Test Main · Personal has unsaved changes" / "Unsaved changes in Swaps and Bank tags."; draft prompt "Unsaved: Bank tags"; Copy confirm's "Unsaved changes in …"; restore's unsaved line) uses it, with file names only in the folded detail.

- [ ] **Step 1: Failing tests**: `session::tests::changes_are_named_by_area`; `app_session_bar_tests::sheet_lists_areas_and_links_to_them` (a bank edit + a swaps edit: two lines; tapping "Swaps: …" shows the Swaps screen); `app_session_bar_tests::sheet_save_saves` and `sheet_discard_needs_no_second_confirm`; `app_accounts_tests::switch_question_names_areas_not_files` (no "entryswaps.dat" in the dialog's visible lines). Update the tests that expected the discard confirm dialog.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander` PASS.
- [ ] **Step 5: Commit** (README "Unsaved changes") — "Changes sheet: what changed in each area, a link to it, Save beside Discard, one confirmation…".

**End of batch 4:** `bash scripts/check.sh --strict`.

---

## Batch 5: desktop composition (Cross M1, M2, M3, B2, B6, ACC-M5)

### Task 18: The window opens at 1280×800; the RuneScape-font note tells the truth (Cross M2, Cross M1)

**Files:**
- Modify: `lib.rs` (`native_options`, doc), `app.rs` (first-frame clamp), `ui/layout.rs` (pure helper), `ui/theme.rs` (`rs_crisp_at`), `ui/settings.rs` (`font_choice`)
- Test: `ui/layout.rs`, `ui/theme.rs` unit tests, `app_ui_tests.rs`

**Interfaces:**
- Changes: `with_inner_size([1280.0, 800.0])`; min stays `[360.0, 480.0]`.
- Produces: `pub fn first_window_size(monitor: Option<Vec2>) -> Vec2` — `min(1280×800, monitor − 48 pt each way)`; `app.rs` applies it once with `ViewportCommand::InnerSize` on the first frame where `layout::monitor_size` is known and the window is larger than the monitor allows (persisted sizes that fit are left alone).
- Produces: `pub fn rs_crisp_at(native_ppp: f32, zoom: f32) -> bool` (`rs_crisp` calls it) and `pub(crate) fn crisp_steps(native_ppp: f32, offered: &[u16]) -> Vec<u16>`.
- Changes: the note: none crisp → `At your display scaling ({native ppp × 100} %) the RuneScape font can't sit on whole pixels; Noto Sans is sharper.`; some → `RuneScape text is crisp at {steps joined " and "}; Noto Sans is sharper at this size.` (no new Interface size steps: dropped, see the end).

- [ ] **Step 1: Failing tests**: `layout::tests::first_window_size_fits_the_monitor` (None → 1280×800; 1366×768 monitor → 1280×720); `theme::tests::crisp_steps_at_common_scales` (ppp 1.0 → contains 100 and 200; 1.25 → empty; 1.5 → empty; 2.625 → contains 100); `app_ui_tests::font_note_is_honest_at_125` (ppp 1.25: the note names 125 % and offers no step).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander layout theme ui_tests` PASS.
- [ ] **Step 5: Commit** (README desktop window size; Settings font note) — "Desktop: opens at 1280×800 (Expanded); the font note says when RuneScape text can't be crisp".

### Task 19: Bank on the desktop: the grid fits the height, the inspector beside it; empty panes get an action (B2, B6, Cross M3)

**Files:**
- Modify: `ui/bank/mod.rs` (`draw` Expanded branch), `ui/bank/grid.rs` (`cell_step` gains the height cap), `ui/swaps.rs` (empty pane), `ui/accounts/mod.rs` (`details` empty state)
- Test: `ui/bank/grid.rs` unit, `app_bank_tests.rs`, `app_swaps_tests.rs`, `app_accounts_home_tests.rs`

**Interfaces:**
- Changes: `cell_step(width: f32, height: Option<f32>, touch: bool) -> f32` — with `Some(h)` (desktop only: `!widgets::finger_sized()`), `step = min(width_step, floor((h − 2·FRAME + GAP) / LAYOUT_ROWS))`, but never below `min(width_step, 40.0)` (below that it scrolls as now). `h` is the height left under the header lines.
- Changes: on Expanded the inspector is no longer `Panel::right` pinned to the window edge: the CentralPanel lays out `[grid frame][SPACE_L][inspector column of inspector_width(room.width), full height]`, left-aligned after the rail; the rest of the width stays empty to the right.
- Changes: the Swaps editor pane with nothing selected: Body/LABEL text "Pick a line, or start a new one." near the top and a "+ New swap" button; Accounts details with nothing open: "No account open." and on the desktop "Click an account to edit it." (a `finger_sized()` branch; Task 21 later moves it onto `tap_word()`) with the Accounts list's first card focusable.

- [ ] **Step 1: Failing tests**: `grid::tests::cell_step_caps_to_the_height`; `app_bank_tests::whole_grid_fits_at_1280x800` (`cell_rect_for_test(7, 9)` inside the grid clip without scrolling); `app_bank_tests::inspector_sits_beside_the_grid_at_1920` (inspector left − grid frame right ≤ `SPACE_L` + 1); `app_bank_tests::inspector_drag_still_adds_at_the_cell` (existing drag-from-inspector test still passes at 1920); `app_swaps_tests::empty_pane_offers_new_swap`; `app_accounts_home_tests::empty_details_say_click_on_desktop`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander bank swaps accounts adaptive layout` PASS.
- [ ] **Step 5: Commit** (README Bank on the desktop) — "Desktop bank: the 10 rows fit the window and Add items sits beside the grid; empty panes offer their action".

### Task 20: Settings: setup first, Results last; "Open Settings" lands on Game folder (ACC-M5, ACC-L5)

**Files:** Modify `ui/settings.rs` (`ui` order, `folders_section`, `retention_section` text, scroll request), `app.rs` (where `out.settings` switches screen), `ui/accounts/mod.rs:253`. Test: `app_ui_tests.rs` / `app_accounts_tests.rs`.

**Interfaces:**
- Changes: order on the desktop: Game folder, Backups folder, Display, Item list/fonts/menus, Keep backups, Results; on Android (no folder sections): Display, Item list/fonts/menus, Keep backups, Results.
- Produces: `SettingsView.scroll_to: Option<SettingsSection>` with `pub(crate) enum SettingsSection { GameFolder }`; set by Accounts' "Open Settings"; the section calls `scroll_to_me(Some(Align::Min))` once and opens itself.
- Changes: Keep backups' unread text: "Not read yet: Refresh on Accounts reads it." (ACC-L5).

- [ ] **Step 1: Failing tests**: `app_ui_tests::settings_puts_folders_first_and_results_last` (y order of the section headers at 1280×800); `app_accounts_tests::open_settings_shows_game_folder` (no-PC-client state → "Open Settings": the Game folder header's rect top is inside the visible area at the top).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander settings accounts ui_tests` PASS.
- [ ] **Step 5: Commit** (README Settings order) — "Settings: the two folders first, Results last; Open Settings goes to Game folder".

**End of batch 5:** `bash scripts/check.sh --strict`.

---

## Batch 6: copy and polish (the Lows)

Lows included (by task): Task 21 — Cross L5, L6, L7; B9, B10; ACC-L3, L4, L6, L8, L9, L10, L11; SG-12, SG-13. Task 22 — Cross L1, L3, L4, L11; B12. Task 23 — Cross L8, L9, L10; B11; SG-10, SG-14, SG-15, SG-16, SG-17; ACC-L7, L12. Task 24 — Cross L12. (ACC-L2 and SG-9 were done in Tasks 16 and 10; B13 and B14 in Tasks 8 and 9; ACC-L5 in Task 20.)

Lows dropped, one line each:
- **SG-4 NPC/object suggestions** (the suggestion half; the warning is in Task 12): the menu index stores NPC and object names lower-cased only, so suggesting them needs an index format change and a rebuild for every user.
- **SG-11 New swap as a full page on Compact:** a structural rework of the form for a Low; the inline form works and Task 11 already shortens the list behind it.
- **ACC-L1 inline Backups list in the details pane:** a second Backups UI to keep in step; Task 19 gives the empty pane its action instead.
- **ACC-L13 a larger floor for muted text on Expanded:** changes the decided type scale; revisit with the title-role question below.
- **Cross L2 title role:** needs a crisp-size decision at fractional scales that Task 18 shows has no good answer at 125/150 %; keep one size until the user picks.
- **Cross M1's optional crisp Interface step (80/160 %):** the user approved only the honest note.

### Task 21: Copy pass: platform words, "…", menus that name their object, plain refusals (Cross L5–L7, B9, B10, ACC-L3/L4/L6/L8–L11, SG-12, SG-13)

**Files:**
- Modify: `ui/widgets/touch.rs` (helper), every hint string listed by `grep -rn '"Tap \|Tap a\|Tap an\|hold or right-click\|Hold or right-click' crates/bankstander/src --include=*.rs` (about 15), `ui/accounts/mod.rs` (`more_entries`, `card_status`, no-root buttons), `ui/session_bar.rs` (chip arrow), `ui/widgets/menu.rs` (menu heading parameter), `controller/toasts.rs` and `ui/settings.rs:234` (refusal wording), `controller/prompts.rs:450` (copy confirm grouping), `ui/accounts/dialogs.rs:38` (Copy Next note), `ui/settings.rs` (Menus "Build"), `ui/swaps.rs` (comma note, "edit it" link), `add_dialog.rs` + `java/dev/bankstander/app/AndroidUi.java` (`showAddDialog` close label), `ui/bank/grid.rs:148`, `ui/bank/side.rs:30`
- Test: `ui/widgets/tests.rs`, `app_ui_tests.rs`, `app_accounts_home_tests.rs`, `app_swaps_tests.rs`, `add_dialog.rs` tests

**Interfaces:**
- Produces: `pub(crate) fn tap_word() -> &'static str` ("Tap"/"Click"), `pub(crate) fn more_word() -> &'static str` ("hold"/"right-click"), both from `finger_sized()`; every hint is built from them. Bank hints: phone `"Tap: bank swaps. Hold and move: drag. Hold: more."`; desktop `"Click an item for its bank swaps; right-click a tag or item for more."` and `"Click a result to add it, or drag it onto the grid."`, drawn at Body size.
- Changes: menu entries that open a dialog end with "…" ("Copy settings to accounts…", "Backups…", "Delete…"); `choose_option` / `dropdown_menu` take an optional heading: account menus are headed by the account's `read_as()`, game-object menus keep "Choose Option".
- Changes: card status says nothing for a missing `entryswapsalt.dat` (ACC-L4); no-root hides Refresh (ACC-L9); the chip shows no ▾ when nothing is open (ACC-L10); one refusal form `"Not {verb}: the game is running"` with "Force close game" (phone) and Retry where it applies (ACC-L11); Copy confirm folded detail grouped by target with area words (ACC-L3); Copy dialog shows "Tick at least one account." while none is ticked (ACC-L6); Menus button "Build" until built (ACC-L8).
- Changes (SG-12): a name with "," shows `A name can't contain ",".`; "Already has a withdraw swap: edit it" → the words "edit it" are a link that opens that line. (SG-13): `AddDialog::open` gains `close: &str`; Swaps passes "Cancel" (secondary style), Bank and Ground keep "Done"; the Java dialog takes the label as a new `showAddDialog` parameter.

- [ ] **Step 1: Failing tests**: `widgets::tests::tap_word_follows_the_platform`; `app_ui_tests::no_tap_on_desktop_hints` (walk every screen at 1280×800 and assert no visible label starts with "Tap" or contains "hold or"); `app_ui_tests::no_right_click_on_phone_hints` (same at 412×915 with the phone flag); `app_accounts_home_tests::card_menu_is_headed_by_its_account_and_uses_ellipses`; `app_accounts_home_tests::missing_alt_file_is_not_a_status`; `app_swaps_tests::comma_name_says_why` and `edit_it_opens_the_line`; `add_dialog::tests::swaps_close_label_is_cancel` (native: the `close` label reaches `show_native`'s request).
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander` PASS; `cargo apk check -p bankstander-android`.
- [ ] **Step 5: Commit** (README wording where quoted) — "Copy pass: Tap/Click by platform, … on commands that open dialogs, menus named by their account, one refusal wording".

### Task 22: Keyboard and screen reader: focus ring, shortcut tooltips, gear state, toast announcements, bank keys (Cross L1, L3, L4, L11, B12)

**Files:**
- Modify: `ui/widgets/chip.rs:37-50` (`focus_ring`, `focus_ring_rounded`), `ui/theme.rs` (`FOCUS`), `ui/session_bar.rs` (Save/Undo tooltips, toast live region), `app.rs:832` (gear selected; tab tooltips; Ctrl+, binding), `ui/widgets/nav.rs` (`collapsible` expanded state), `ui/bank/grid.rs` / `ui/bank/mod.rs` (keys)
- Test: `ui/widgets/tests.rs`, `ui/theme.rs`, `app_ui_tests.rs`, `app_session_bar_tests.rs`, `app_bank_tests.rs`

**Interfaces:**
- Produces: `pub const FOCUS: Color32 = HEADING;` — the ring is 2 px FOCUS drawn 2 px outside the visual (a gap), never GOLD. Test pins contrast ≥ 3:1 on BG, PANEL, BAR, PRIMARY_FILL, SELECTED_FILL.
- Produces: `pub(crate) fn shortcut_tip(resp: Response, what: &str, keys: &str) -> Response` — desktop only (no-op when `android_like()`); `keys` shown as "Ctrl+S" (macOS "⌘S" via `cfg!(target_os = "macos")`). Applied: Save (Ctrl+S), Undo (Ctrl+Z), the four tabs (Ctrl+1–4), the gear "Settings (Ctrl+,)" with a new Ctrl+, binding, ⋯ "More for X", ✎ "Edit X".
- Changes: the desktop gear is drawn and exposed selected while Settings shows (`WidgetInfo::selected`).
- Changes: toasts expose an AccessKit live region (Polite for Ok/Info, Assertive for Failed) on the desktop; `collapsible` exposes `expanded`.
- Changes (B12): with a selected bank item on the desktop, Delete removes it (same Undo toast as the menu), arrow keys move the selection, Alt+arrow moves the item one cell (`Op::Place`).

- [ ] **Step 1: Failing tests**: `theme::tests::focus_ring_is_not_gold_and_reads`; `widgets::tests::focus_ring_has_a_gap`; `app_ui_tests::save_and_tabs_have_shortcut_tooltips` (hover Save at 1280×800: tooltip text contains "Ctrl+S"; none under the phone flag); `app_ui_tests::gear_is_selected_on_settings`; `app_session_bar_tests::failed_toast_is_an_assertive_live_region` (AccessKit node `live() == Live::Assertive`); `app_ui_tests::collapsible_exposes_expanded`; `app_bank_tests::delete_key_removes_the_selected_item` and `alt_arrow_moves_it`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander` PASS; `focus_ring_hugs_the_visual` (existing) still passes.
- [ ] **Step 5: Commit** (README keyboard shortcuts list) — "Desktop keyboard: a focus ring of its own, shortcut tooltips, Ctrl+, for Settings, bank Delete and arrows; toasts are announced".

### Task 23: Visual polish: disabled Save, one gutter, quieter rows, drag labels, small form fixes (Cross L8–L10, B11, SG-10, SG-14–17, ACC-L7, ACC-L12)

**Files:**
- Modify: `ui/widgets/button.rs:74-86` (disabled fill), `ui/theme.rs` (DISABLED_INK comment; `SCREEN_GUTTER`), the screen frames in `app.rs`/`ui/accounts/mod.rs`/`ui/settings.rs`/`ui/ground.rs`, `ui/ground.rs` (`row`: muted × at a fixed right edge, the hint sentence goes; search fills the row), `ui/settings.rs` (Refresh buttons named by their row; "Item labels" sub-heading; Keep backups validation on Apply/lost focus), `ui/bank/mod.rs:470` (panel sized to content), `ui/swaps.rs` (`page` head: name before context; `drag_label` offset and dash stripped; insertion line; "+ custom" Enter)
- Test: `ui/theme.rs`, `app_visual_tests.rs`, `app_ground_tests.rs`, `app_layout_tests.rs`, `app_swaps_tests.rs`, `app_ui_tests.rs`

**Interfaces:**
- Changes (L10): a disabled button on BAR gets a BG fill, so DISABLED_INK reads 2.9:1; the theme comment says where. Test pins `contrast(DISABLED_INK, BG) >= 2.9`.
- Produces: `pub const SCREEN_GUTTER: f32 = SPACE_M;` (12) applied by every screen's frame on Compact; the bank rail stays flush (it is a rail, not content).
- Changes (SG-16, L9): Ground rows end in a muted × in a `touch_slot` at one fixed right edge, named `"Remove {name}"`; the "Hold or right-click a name to remove it." sentence goes (the count stays). Settings' three Refresh buttons are named "Refresh item list", "Refresh fonts", "Refresh menus".
- Produces (B11): `fn side_panel_height(content: f32, available: f32, editing: bool) -> f32` — `content` clamped between `SIDE_MIN_H` and `SIDE_SHARE` (0.6 while the line editor is open) of `available`, keyboard rule unchanged.
- Changes (SG-10): the page head reserves the name first; the context is cut, then dropped. (SG-14/15): `drag_label(ui, text, p, touch)` strips a leading "-" (struck-through text), sits above-left of the pointer (above the finger on touch), and the target shows a 2 px insertion line instead of a filled row. (SG-17): Enter / IME action in "+ custom" adds when the text is valid. (ACC-L7): "Item labels" sub-heading groups the herb/plant ticks and Label length. (ACC-L12): "Keep at least 5 backups." shows only after Apply is pressed or the field loses focus.

- [ ] **Step 1: Failing tests**: `theme::tests::disabled_save_reads_on_its_fill`; `app_layout_tests::screens_share_one_gutter` (412×915: first content x of Accounts, Swaps, Ground, Settings all equal 12 ± 0.5); `app_ground_tests::remove_is_a_quiet_cross_at_one_edge` (all × rects share `right()`; node "Remove Gold ring" exists; no "Hold or right-click" text); `bank::tests::side_panel_height_follows_content`; `app_swaps_tests::page_head_keeps_the_name` (360×800, 125 %: the name is not cut while the context is); `app_swaps_tests::drag_label_hides_the_dash_and_clears_the_target`; `app_swaps_tests::enter_adds_a_custom_option`; `app_ui_tests::keep_backups_waits_for_apply`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander` PASS (pinned sizes in `app_visual_tests.rs` updated and named in the commit).
- [ ] **Step 5: Commit** — "Polish: readable disabled Save, one screen gutter, quiet Ground ×, content-sized bank panel, drag labels off the target…".

### Task 24: An application icon (Cross L12)

**Files:**
- Create: `app_icon.rs` (procedural, original art: no Jagex material), `crates/bankstander-android/res/mipmap-{mdpi,hdpi,xhdpi,xxhdpi,xxxhdpi}/ic_launcher.png` (generated by the ignored test below and committed)
- Modify: `lib.rs` (`native_options().with_icon`), `crates/bankstander-android/Cargo.toml` (`[package.metadata.android] resources = "res"`, `application.icon = "@mipmap/ic_launcher"`)
- Test: `app_icon.rs` unit tests

**Interfaces:**
- Produces: `pub(crate) fn app_icon_rgba(size: u32) -> Vec<u8>` — a PANEL-filled rounded square with a BORDER edge and two GOLD arrows forming a swap motif; `pub(crate) fn app_icon() -> egui::IconData` at 256 px.
- `#[test] #[ignore] fn write_android_launcher_icons()` writes the five PNGs (48, 72, 96, 144, 192 px) with the `image` crate.

- [ ] **Step 1: Failing tests**: `app_icon::tests::icon_is_square_and_opaque_inside` (len = size²·4; the centre pixel is GOLD or PANEL; corners transparent); `app_icon::tests::icon_has_gold`.
- [ ] **Step 2–4:** FAIL → implement → `cargo test -p bankstander app_icon` PASS; `cargo test -p bankstander write_android_launcher_icons -- --ignored`; `cargo apk check -p bankstander-android`.
- [ ] **Step 5: Commit** — "An app icon of our own: the desktop window and the Android launcher".

**End of batch 6:** `bash scripts/check.sh --strict`; `docs/device-checklist.md` gains the phone checks only a device shows (drag above the finger, auto-scroll feel, two-line chip at 360 dp, the launcher icon, TalkBack unchanged).
