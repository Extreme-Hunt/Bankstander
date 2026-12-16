# UX step 6: the app beside the mockups ("Route B on the phone")

App: `density_screenshots` (412×915, 2.625 px/pt, phone touch size, RS fonts), PNGs `density-*.png` in this folder (git-ignored). App sizes are in dp (egui points), from `painted_for_test` (painted boxes) and the accesskit rects (hit slots), printed by the test (`density-boxes.txt`), or from the PNG ÷ 2.625 where neither applies. Mockup: px from `mockups.html` CSS; dp geometric = px × 1.746, dp text-proportional = px × 1.43 (`context.md`). Body text: mockup 10.5 px (18 / 15 dp), app 15 dp: so the text-proportional column is the fairer one.

| element | mockup px | mockup dp (geom / text) | app dp | verdict |
|---|---|---|---|---|
| session bar | 34.5 tall | 60 / 49 | row of 48 slots at y 8–56, rule at 63 | same (geometric); the row is 48, the bar with its margins 63 |
| Save | 21.5 tall | 37.5 / 31 | 68.6 × 36 painted, 48 slot | same |
| unsaved pill | 15.5 tall | 27 / 22 | 99.5 × 28 painted, 48 slot; reads "• 3 changes" (mockup "● 3") | same height; wider: words, not a bare count |
| account | text + ▾, no box | — | unboxed text + ⏷, cut with "…", 151 slot | same |
| Undo | (none) | — | 32 × 32 boxed, 48 slot | differs: the mockup has no Undo in the bar |
| search | 24.2 tall, full width | 42 / 35 | 49.2 tall, full width (was 320 of 388: fixed) | taller: a text field is painted = hit, so it keeps ≥ 48 |
| filter pill | 16.2 tall, gap 4 | 28 / 23, gap 7 / 6 | 28 painted, 40 × ≥ 48 slot, gap 8; text sans Body 15 | same; text same as body text in both (mockup pills inherit 10.5 px) |
| filter rows | 1 row (4 pills) | — | 2 rows, 40 apart (8 pills) | differs: ruling, pills wrap; 8 filters vs the mockup's 4 |
| card (one chip row) | 51 tall, gap 6 | 89 / 73, gap 10 / 9 | 90 tall (1 + 8 top margin + 40 name band + 40 chip band + 1), gap 8 | same (geometric); was 98 |
| header → chips in a card | ~21.5 centre to centre | 37.5 / 31 | 40 centre to centre (was 48) | same (geometric) |
| chip | 17 tall | 30 / 24 | 28 painted, 40 × ≥ 48 slot, slots 8 apart | same |
| chip rows (wrapped) | ~4 apart | 7 / 6 | 40 apart (12 blank; was 48) | differs: 40-dp bands |
| ✎ | unboxed glyph | — | unboxed glyph on the name's centre line, 48 × 48 slot at the row end, reaching up into the card's 8 dp top margin | same |
| sprite slot | 14 square, NPC gets a grey placeholder | 24 / 20 | 32 square; NPC lines keep it empty so names align | differs only in the placeholder (alignment is pinned by `swap_line_shows_item_sprite_not_for_npc`) |
| editor header | in the session-bar row: ← name · ctx ⋮, unboxed | 60 / 49 | own 48 band under the bar: boxed ← 32, name · context, boxed ⋯ 32 | differs: one more row (48 + rule), boxed icons |
| caption | "The first is the left-click", pixel font | — | "The first is the left-click.", sans muted | differs: sans (plan: hints and notes in the sans) |
| option row | 26.2 tall, gap 6 | 46 / 37.5, pitch 56 / 46.5 | 36 painted, pitch 48 (12 apart) | same (denser than the mockup) |
| ↓ ✕ | muted glyphs, "left-click" on the first row | — | glyphs in 48 × 48 cells on every row, the first too | differs: the first row keeps ↓ ✕ |
| "Available" chips | chip + dashed "+ custom" | 30 / 24 | 28 painted, dashed "+ custom" | same |
| action button | 29.5 tall, full width | 52 / 42 | 48 × 360 (full) | same |
| bottom navigation | 10 px pixel text, padding 7 | 50 / 41 | 56 (48 + 8), small sans, gold ink + 2 dp line on the shown one, gear for Settings | same idea (text only in both); 6 dp taller |
| bank cell | 8 columns, ~21.4 px, gap 3 | 37 / 31 | 8 columns, 41 × 41 | same (4 dp larger) |
| tag strip | 22 px squares, gap 4 | 38 / 31, gap 7 / 6 | 47 painted, 48 slot, pitch 52 | differs: touch-sized squares |
| bank hint | "Tap an item for its swaps · hold for more" (1 line) | — | "Tap an item for its swaps; hold for more." (1 line, on touch; the desktop keeps right-click) | same (fixed) |
| labels (herb, plant) | (none in the mockup) | — | overlay 12 dp, bottom-left, 1 dp in; OAK white, OAK (w) blue, MAG white; R/G/TOR, grimy green | n/a: no clipping; the ink clears a selected cell's gold edge by 1 dp |

## Fixed in this task

- The phone's search spans the list's width (was capped at 320 of 388 dp, leaving a gap at the right). Test `phone_search_spans_the_width`.
- Ruling (40-dp rows): on the phone, wrapped chip rows, wrapped filter-pill rows and a swap card's name band are 40 apart; their hit slots fill the band (at least 48 wide) and never overlap. The ✎ keeps 48 × 48, its slot ending with the name band and reaching up into the card's 8 dp top margin. Isolated controls (buttons, ✎, ←, ⋯, option rows, Save) keep ≥ 48. Desktop unchanged. Tests `wrapped_rows_are_40_apart`; the touch sweep lets chips and pills (filed by `note_row_slot`) down to exactly 40, nothing lower and nothing else.
- The bank panel no longer says twice that the first option is the left-click: with an editor open, its hint is "Tap a swap to edit it; hold to drag." Test `bank_panel_says_left_click_once`.
- The bank hint on touch is one line, "Tap an item for its swaps; hold for more." (desktop unchanged). Test `bank_hint_is_one_line_on_the_phone`.

## Remaining differences, for the user

1. **Wrapped chip and filter-pill rows are 40 apart;** the mockup's chips wrap 7 dp apart. The filters take two rows because there are 8 of them (the mockup shows 4). The card is now 90 dp (mockup 89 geometric, 73 text-proportional).
2. **The pills keep the ruled edge, with no BAR fill.** Confirmed: unselected pills are an EDGE_CONTROL ring on the page, the selected one SELECTED_FILL.
3. **The option row's first entry keeps ↓ ✕** (the mockup shows "left-click"). Confirmed; the gold bar and ink mark it.
4. **The editor's header is its own row, with boxed ← and ⋯.** The mockup puts "← Battlestaff · Bank · Deposit ⋮" in the session-bar row, unboxed: about 56 dp more list on the editor page.
5. **The session bar is 48 vs 60.** Struck: the row is 48, but the bar with its margins is 63 dp, the mockup's 60.
6. **The bottom navigation is text-only.** Struck as a difference: the mockup's is text-only too. It is 56 dp vs 50.
7. **NPC lines leave the sprite slot blank;** the mockup draws a grey placeholder. Names stay aligned in both.
8. **The search field is 49 dp tall** (mockup 42 / 35): a text field's painted box is its hit area.
9. **The ✎'s slot reaches 8 dp above its painted band** into the card's top margin (it stays inside the card), so a card's top margin is 8 dp and its bottom 0: the name sits a little lower in the card than the chips do above its bottom edge.

No clipped text, no overlapping tap targets and no stray gold found in the scenes (gold: the selected tab, nav item, tag, cell, left-click bars, Save's primary edge, all as specified).
