# UX step 4: visual pass (refined RuneScape) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The app keeps its RuneScape look but reads clearly: pixel faces only for game words and chrome, a readable sans for data and prose, one primary/disabled/unsaved treatment, a spacing scale, three distinct tab levels and a bank grid that looks like the game's.

**Architecture:** Tokens live in `ui/theme.rs`; every widget in `ui/widgets.rs` reads them. Font families are split into chrome (pixel bold), game words (pixel plain), and sans (body/small/meta). The Android native dialogs get the same tokens through `native_bus::look()`.

**Tech Stack:** Rust, egui/eframe 0.35, egui_kittest (+ wgpu screenshot tests, ignored by default). Android via cargo-apk (Java dialogs in `crates/bankstander/java`).

**Spec:** `docs/superpowers/specs/2026-12-15-bankstander-ux-overhaul-design.md` — "Step 4: visual pass (refined RuneScape)"; tokens from `docs/superpowers/specs/references/2026-12-15-ux-review/2-visual-design.md`, proposal A.

## Global Constraints

- `cargo test --workspace` green, no warnings; `cargo apk check -p bankstander-android` clean when Android/Java code is touched. UI checks only via egui_kittest; never launch the GUI app.
- Tokens (exact): PRIMARY_FILL `#5a3d1c`, PRIMARY_EDGE = GOLD `#cf8a3e`; EDGE_CONTROL `#7a6a52` (edges of buttons, inputs, chips); BORDER `#3e3428` stays for passive frames; DISABLED_INK `#6a5e4e`, disabled = transparent fill + 50 % edge + DISABLED_INK, no shadow; UNSAVED = WARNING `#e0b04a` on UNSAVED_FILL `#3a2e12`; spacing SPACE_XS 4, SPACE_S 8, SPACE_M 12, SPACE_L 16, SPACE_XL 24, SPACE_XXL 32.
- Type roles: pixel faces for screen and section titles, buttons, tabs, swap option names, tag names, the Choose Option menu and item overlays; readable sans (bundled Ubuntu, today's fallback) for account names, numbers, dates, paths, hints, dialog bodies, checkbox and radio labels. Section titles sentence case, no letter-spacing. Meta/small text at least 13 pt.
- Gold is for selection and focus only; unsaved is the amber pill only.
- Text shadow only on imagery (grid overlays, herb labels).
- Touch targets stay 48 dp on the phone (painted widgets keep their own `min_touch`); static text rows are not padded to touch height.
- Step 1 accessibility rules hold (distinct accessible names, focus rings, AA contrast tests in theme.rs stay green or are updated to the new tokens with AA still met for text).
- No attribution lines in commits. Never commit Jagex data (sprites/fonts are downloaded at runtime only).

## Review Focus

1. With the RS fonts built, body text (account names, hints, dialog bodies, numbers) is sans, and game words (chips, option rows, tag names, menu) stay pixel.
2. Disabled buttons are clearly disabled but legible; the disabled Save never looks like a primary action.
3. Removing the global `interact_size` bump leaves every tappable control at 48 dp on the phone (the touch-size tests stay green).
4. A bank item without a sprite shows its first letters (never a box in a box), with the id in the tooltip, in every place items appear (grid, add dialog, row icons, Android native dialog).
5. Herb labels stay pixel (RS Small) with a shadow even though the "small" family becomes sans.

---

### Task 1: Tokens and type roles

**Files:** `ui/theme.rs` (tokens, `definitions`, `text_styles`, tests), `ui/widgets.rs` (`caps_title`, `collapsible`, `tick_row`/`checkbox`, `chip`, `option_row`, `menu`, `tooltip`, `shadowed` callers), `herb_labels.rs`, tag-name painters in `ui/bank/grid.rs`. Tests: `theme.rs` tests, a new `app_visual_tests.rs`.

**Interfaces:**
- Produces in `theme`: `EDGE_CONTROL`, `PRIMARY_FILL` (new value), `PRIMARY_EDGE` (= GOLD), `DISABLED_INK`, `UNSAVED_FILL`, `SPACE_XS..SPACE_XXL`; `SMALL_SIZE` 13.
- Produces font families: `"label"` (chrome: RS Bold 12 → Pixelify → default), `"game"` (game words: RS Plain 12 → Pixelify → default), `"title"` (as today), `"body"`/`"small"` = the default sans chain first (Ubuntu), `"overlay"` (RS Small/Plain 11 → Pixelify) for herb labels and item overlays. `theme::game_style()` returns the `"game"` text style. Keep the default chain as the last fallback in every family (the ⚙ glyph test).
- Section titles (`caps_title`, `collapsible`): sentence case as written, letter-spacing 0. Checkbox/tick labels: sans. Chips, option rows, tag names, Choose Option rows: `"game"`. `shadowed` removed from chrome (buttons, tabs, collapsible, tick rows, dialog titles, menu header, tooltip title); kept for herb labels and grid overlays.

- [ ] **Step 1: Write the failing tests.** Update `install_fonts_with_rs_puts_rs_first` / `install_fonts_without_rs_uses_fallbacks` to the new chains (body[0] is the sans; game[0] is rs_plain12; label[0] rs_bold12; overlay[0] rs_plain11); `section_titles_are_sentence_case` (a collapsible "Keep backups" paints "Keep backups", not "KEEP BACKUPS"); `chips_use_the_game_face`, `dialog_body_uses_sans`, `checkbox_label_uses_sans` (inspect galley font family); `herb_label_stays_pixel`; `no_shadow_on_buttons` (no BLACK shape offset under a button label).
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: pixel faces for game words and chrome, a readable sans for data`

### Task 2: Buttons, disabled, unsaved

**Files:** `ui/widgets.rs` (`any_button`, `chip`, `option_row`, `segmented*` edges, text field edges in `text_input.rs`), `ui/session_bar.rs` (change pill), `ui/accounts/mod.rs` (`card`), `text_input.rs`/`native_bus` Look + `java/.../AndroidUi.java` (mirror new tokens). Tests: `app_visual_tests.rs`, `text_input.rs` tests.

**Interfaces:**
- Primary: PRIMARY_FILL + 1 px PRIMARY_EDGE, HEADING ink (contrast test ≥ 4.5:1). Plain/controls: EDGE_CONTROL edges. Disabled (every look): no fill, edge at 50 % alpha of its normal edge, DISABLED_INK, no top highlight, no shadow.
- Unsaved: the session-bar pill uses UNSAVED_FILL + WARNING edge/ink. The open account's card keeps the gold edge (selection) and, when it has unsaved changes, shows the same amber pill "● n changes" (no other unsaved colour anywhere).
- Android Look carries EDGE_CONTROL and PRIMARY_FILL to the native dialogs.

- [ ] **Step 1: Write the failing tests.** `primary_button_colours` (fill PRIMARY_FILL, edge GOLD); `disabled_button_is_transparent_with_disabled_ink`; `controls_use_edge_control`; `unsaved_pill_colours`; `card_shows_unsaved_pill`; contrast tests for HEADING on PRIMARY_FILL and WARNING on UNSAVED_FILL; native look carries the new tokens.
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.** Run `cargo apk check -p bankstander-android` (Java touched).
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: one primary, one disabled and one unsaved look`

### Task 3: Spacing scale; rows no longer padded

**Files:** `ui/theme.rs` (`apply`), `ui/widgets.rs`, `app.rs`, `ui/session_bar.rs`, `ui/accounts/*`, `ui/settings.rs`, `ui/bank/*`, `ui/swaps.rs`, `ui/ground.rs`, `add_dialog.rs`. Tests: `app_layout_tests.rs`, `app_visual_tests.rs`.

**Interfaces:**
- Every hard-coded spacing number becomes a `SPACE_*` token (snap to the nearest step; 3 pt bank cell gap and 2 pt focus ring stay as named local constants with a comment).
- `theme::apply` no longer raises `interact_size.y` to `min_touch()`; each tappable widget keeps its own 48 dp minimum (buttons, chips, segmented, tabs, collapsible headers, rows that are tap targets, text fields).

- [ ] **Step 1: Write the failing tests.** `static_text_rows_are_not_touch_height` (a muted hint row on the phone is shorter than 48); keep `account_controls_are_touch_sized`, `rows_fit_phone_width` and the other touch tests green; `spacing_tokens_are_the_scale` (4/8/12/16/24/32).
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: a 4-pt spacing scale; only controls are touch height`

### Task 4: Three tab levels

**Files:** `ui/widgets.rs` (`segmented*`, `underline_tabs_named`, new `filter_pills`), `app.rs` (`screen_bar`), `ui/swaps.rs` (filters), `ui/accounts/mod.rs` (Keep backups Forever/Custom), `ui/settings.rs` (label length). Tests: `app_visual_tests.rs`, `widgets.rs` tests.

**Interfaces:**
- Screens: boxed segmented in the `"label"` pixel face (selected SELECTED_FILL + GOLD edge as today).
- Sub-tabs: underline, pixel, with a focus ring (carried from step 1).
- Filters: `widgets::filter_pills(ui, &mut value, &options, name: impl Fn(&str) -> String)` — separate small pills (sans, `SPACE_S` gap), selected SELECTED_FILL fill with no gold edge, idle transparent with EDGE_CONTROL edge; 48 dp tall on the phone. Used by the swaps filters and the New swap kind tabs; Keep backups and label length stay segmented (they are choices, not filters).
- Fix the segmented focus-ring overpaint (paint rings after all cells).

- [ ] **Step 1: Write the failing tests.** `screen_tabs_use_pixel_face`; `filters_are_pills_without_gold`; `underline_tab_has_focus_ring`; `segmented_ring_not_overpainted`; accessible names unchanged ("Show {l}", "New swap: {l}").
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: three tab levels: screens, sub-tabs and filter pills`

### Task 5: Bank grid like the game's; one item fallback

**Files:** `ui/bank/grid.rs` (`grid`, `strip`, `drag_overlay`), `ui/widgets.rs` (`paint_slot`, `paint_item_slot`, `RowIcons::paint`), `ui/picker.rs` (`Items::paint`), `add_dialog.rs` (`row`), `herb_labels.rs`, `java/.../AndroidUi.java` (`bindRow`), `android.rs`/`native_bus` (fallback text to Java). Tests: `app_bank_tests.rs`, `app_visual_tests.rs`, picker/add_dialog unit tests.

**Interfaces:**
- Empty cell: a faint dot (BORDER, 1.5 px radius) at the cell centre; no box. Filled item: no box; a box (HOVER_FILL/HOVER_EDGE) only on hover or as the drop target; selected keeps SELECTED_FILL + GOLD + glow.
- Sprite scale: whole-pixel scale computed in physical pixels (`cell * ppp`); 2× when the physical cell is ≥ 72 px. Raise the cell cap so a wide desktop window can reach it (cap 80 pt).
- `picker::fallback_letters(name: &str) -> String` (first letters of up to two words, e.g. "Rune arrow" → "Ra"; unknown name → "?"), painted MUTED in the `"overlay"` face, centred; the id only in the tooltip. Used by `Items::paint`, `add_dialog` rows, `RowIcons::paint`, and passed to Java for `bindRow` (draw the letters when no bitmap).
- Herb labels: `"overlay"` face + 1 px shadow, bottom-left (as today, pinned by test).
- Tag strip: active tag keeps the gold box; the "+" new-tag slot gets a dashed EDGE_CONTROL edge (review L6).

- [ ] **Step 1: Write the failing tests.** `empty_cells_are_dots`; `items_are_unboxed_until_hovered`; `sprites_double_at_72_physical_px`; `fallback_letters_cases`; `missing_sprite_shows_letters_everywhere` (grid, add dialog row, row icon); `herb_label_bottom_left_with_shadow` (existing pin stays).
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.** `cargo apk check -p bankstander-android` (Java touched).
- [ ] **Step 4: `cargo test --workspace`.**
- [ ] **Step 5: Commit.** `Editor: the bank grid looks like the game's; one fallback for items without a picture`

### Task 6: Carried fixes

**Files:** `add_dialog.rs`, `ui/picker.rs` (search LIMIT+1), `android.rs`, `ui/bank/mod.rs` (`open_new_tag_picker`), `ui/accounts/mod.rs` (`card`, `card_status`, `more_entries`), `ui/swaps.rs` (`line`), `app.rs` + `ui/session_bar.rs` (toasts vs modals), `crates/osrs-sync/src/report.rs` (copy line), layout/wording sweep tests. Tests: as named.

**Interfaces and behaviour:**
- **Limit note.** Search asks for `LIMIT + 1` matches; the note shows only when matches were cut (more than fit), whatever extra row ("Use …"/"Hide …") is prepended; the same rule feeds the Android native dialog.
- **Bank error.** Opening or closing the New tag panel clears `self.error`.
- **Card "Last saved".** The open and other cards show `Last saved 21:40 · backed up` from the newest backup set of that account (`osrs_sync::list_backups`, local time, today as "21:40", other days as "12 Dec 21:40"); no line when the account has no backups. Cached with the account status read.
- **"Backups…"** in the ⋯ only when the account has backups.
- **Toasts vs modals.** While a modal is open, toasts are not drawn and their timers pause; they come back when it closes.
- **Long swap names.** The name truncates with "…" so the context label and ✎ stay on the name row; the full name in its tooltip.
- **Results copy line.** `"{label} copy -> {target}"` becomes `"{label}'s settings -> {target}"` (update the pins in osrs-sync and the editor).
- **From the step 3 final review:** Undo (bar, Ctrl+Z/Ctrl+Shift+Z, toast) is disabled or deferred while a job runs, like Save; Ctrl+Z is ignored while a Choose Option or ⋯ menu is open; the swaps hint becomes `"{shown} of {total} lines. Tap a swap to edit its line; hold or right-click for more."`; `mark_changed` loses its unused `kind` parameter; `changes_by_area` counts a preferences2 area only when that area differs (`prefs_areas`); `dirty()` treats an unencodable parsed file as not dirty unless it was edited; Undo of "Remove from list" reopens the session it closed when that account was open.
- **Tests to add:** card status lines "Game running: close it to save", "Files unreadable", "Not found in the game on this device"; the layout sweep drives the Delete and Remove steps and the card status variants at all phone sizes.

- [ ] **Step 1: Write the failing tests.** `limit_note_only_when_cut` (49 matches + extra row: no note; 51 matches: note; exactly 50: no note); `new_tag_panel_clears_error`; `card_shows_last_saved`; `backups_entry_hidden_without_backups`; `toasts_hidden_under_modal`; `long_name_keeps_pencil_on_row`; the card status tests; sweep scenes.
- [ ] **Step 2: Run; confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: `cargo test --workspace`; `cargo apk check -p bankstander-android`.**
- [ ] **Step 5: Commit.** `Editor: carried fixes: limit note, last saved on cards, toasts under dialogs, long names`

### Task 7: Screenshot check and APK

- [ ] **Step 1:** Run the ignored screenshot tests (`cargo test -p bankstander -- --ignored screenshots fit_screenshots accounts_screenshots swap_editor_screenshots bank_screenshots ground_screenshots`) and look at every PNG for clipped text, wrong faces, boxes-in-boxes, gold used for unsaved, and missing focus rings. Fix what's found (TDD where testable).
- [ ] **Step 2: `cargo test --workspace`; `cargo apk check -p bankstander-android`.**
- [ ] **Step 3: Commit** any fixes: `Editor: visual pass fixes from the screenshots`.
- [ ] **Step 4: Build the APK** (controller): `cargo apk build -p bankstander-android --release`.
