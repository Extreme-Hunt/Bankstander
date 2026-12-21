# UI/UX review: Bank view

Scope: tag rail, grid (cells, labels, drag/drop, hold delay, scroll), Add items (phone dialog, desktop inspector), item and tag menus, bank swaps panel, below-row-10 list, full tag, empty/no-tag states, phone and desktop layouts.
Evidence: shots/bank-* (phone 412x915, 360x800 at 100/110/125 %, landscape 915x412; desktop 1280x800, 1536x864, 1920x1080, 2560x1440, Interface 100 to 200 %), source `crates/bankstander/src/ui/bank/{mod,grid,side}.rs`, `ui/widgets/{menu,drag,touch,slot}.rs`, `add_dialog.rs`, `java/.../AndroidUi.java` (the phone's native add dialog), README "Bank: 10 rows", UX overhaul spec.
Limits: the phone's real Add items dialog is native Java and not rendered (the egui dialog in the phone shots is its desktop twin; I read the Java for parity). Several phone shots were taken without the phone touch flag, so they show the desktop hint ("…hold or right-click…"). That is a capture artefact: the device shows "Tap an item for its swaps; hold for more." (`grid.rs:148`). The `Rt`/`Ds` letters and the `?` icons come from the fixtures, not from defects. No pointer or touch interaction was run. Drag findings come from source, checked against the drag-in-progress shots.

Comparison with the game: the in-game bank tag view has a column of icon-only tag tabs on the left of an 8-wide grid of item slots. A layout is arranged by dragging inside it. The app follows that silhouette closely (icon rail on the left, 8 columns, sunken slots, the game's 3 pt slot gap, "Choose Option" menus with the item name in orange). This is the screen's strongest asset. Most findings below are about what an editor needs on top of the game's model: reaching rows that are scrolled away, placing new items, and getting feedback about the tag's limits.

---

## Findings

### B1. On a short viewport, an item can't be dragged to a row that is scrolled out of view. High
- **Location:** Bank grid while a drag is in progress, `grid.rs:178` (grid `ScrollArea`), `grid.rs:326-352` (`finish_drag`), `mod.rs:510`. Most visible in phone landscape 915x412 (`bank-grid-phone-landscape-915x412-rs.png`: 3.5 of 10 rows visible), and in portrait with the bank swaps panel open (`bank-item-selected-swaps-panel-phone-412x915-rs.png`: about 7.5 rows visible, minus the toast). Also at desktop 1280x800 (`bank-inspector-add-search-ranarr-desktop-1280x800-rs.png`: rows 9 and 10 below the fold).
- **Observed:** nothing scrolls the grid while an item, a below-row-10 item or an inspector row is being dragged. There is no edge auto-scroll in the bank code, and egui's ScrollArea does not scroll for a dragged widget. A drop lands only on a cell under the pointer inside the visible clip (`Grid::cell_at` checks `clip.contains`). The item menu has no "Move" entry for items (tags have Move up/down). The tag strip (up to 20 tags at 52 pt each, so it scrolls on the phone) has the same gap; there, Move up/down works one step at a time.
- **Consequence:** in landscape, an item can't be moved from row 1 to row 8 in one gesture. The owner has to hop it through a free visible cell, scroll, and drag again, which needs a free cell in view. On the phone, the below-row-10 list sits under the grid, so with the panel open or in landscape its items can't be dragged up into the top rows. "Move them up" is the only route there, and it picks the cells itself. Arranging a layout is this screen's main task.
- **Correction:** while a bank drag is active and the pointer is within roughly one cell of the grid's (or strip's) top or bottom edge, scroll that area each frame at a speed that grows toward the edge (`ui.scroll_with_delta` inside the grid's ScrollArea), and request repaints. Add a kittest test for a landscape drag from row 0 to row 9.
- **Certainty:** source-derived risk (no auto-scroll code anywhere in `ui/bank`; the clipped viewports are confirmed in the renders).

### B2. The grid is sized from width only, so the 10-row layout is never seen whole on short or wide windows. Medium
- **Location:** `grid.rs:168` (`step = (available_width …)/8`, clamped 20 to 80). Shots: desktop 1280x800 (rows 9 and 10 cut off, roughly 450 pt of unused width to the right of the grid inside its pane), landscape 915x412 (57 pt cells, 3.5 rows).
- **Observed:** the cell size follows the pane's width and ignores the height left for the 10 game rows.
- **Consequence:** on desktop, where height is the limit, the owner scrolls a grid that would fit at about 66 pt cells (still twice the game's slot size). The whole layout can't be compared at a glance, and B1 applies to the bottom rows. In landscape, the cells are larger than the portrait ones while showing a third of the layout.
- **Correction:** on desktop, take `step = min(width-step, (available_height - frame) / 10)`, with a floor (about 40 pt) below which it scrolls as now. On the phone, keep the width rule in portrait, where the layout is meant to scroll. In landscape, consider the same height cap down to the touch floor, and rely on B1 below it.
- **Certainty:** confirmed in render (1280x800, landscape).

### B3. A refusal ("This tag is full…", a refused rename) stays on screen after switching tags, in danger red. Medium
- **Location:** `mod.rs:343-355` (opening another tag clears the selection, the rename and the swaps panel, but not `self.error`), `grid.rs:142-146` (the error is drawn above whichever tag is open), `mod.rs:397-407`. Shot: `bank-full-tag-add-refused-phone-412x915-rs.png`.
- **Observed:** `error` is cleared only by a successful edit, a reload or refresh, or opening or closing the New tag panel. After "This tag is full: the game shows 10 rows of 8. Remove an item first." on tag A, opening tag B (with free room) still shows that sentence above B's grid. The message uses DANGER red for what is a normal limit. On desktop it appears top-left above the grid, while the tap that caused it was in the inspector about 1000 px to the right.
- **Consequence:** the owner is told a tag is full when it isn't, and may remove items from the wrong tag. A stale error in red reads as an app failure.
- **Correction:** clear `error` when the open tag changes, and also when the add dialog or inspector query changes. Show the full-tag refusal in WARNING (the colour already used for the below-row-10 note), and on Expanded also show it in the inspector, under the search field. See B4 for preventing the refusal in the first place.
- **Certainty:** source-derived (state flow read end to end). The red refusal is confirmed in render.

### B4. Add items gives no warning that a tag is full, and doesn't show which items are already in the tag. Phone and desktop also differ. Medium
- **Location:** `mod.rs:531` (Add items enabled for a full tag), `side.rs:256-258` (dialog ✓ = "added since it opened"), `side.rs:139, 164` (inspector ✓ = "already in the tag", and a tap on it silently does nothing), AndroidUi `showAddDialog`. Shots: `bank-add-picker-full-tag-phone-412x915-rs.png` (dialog over a full 80/80 tag, no hint), `bank-full-tag-80-items-*`, `bank-inspector-add-search-ranarr-desktop-*`.
- **Observed:** (a) on the phone, Add items opens normally on a full tag. The first tap is refused, the dialog closes, and the reason appears behind it. (b) The header says "80 items", not how many of the 80 cells are used. (c) In the phone dialog, an item already in the tag has no mark, so a tap adds a second copy. In the desktop inspector the same item is ticked, and a tap is silently ignored (adding a second copy there needs the item menu's Duplicate).
- **Consequence:** wasted round trips at the limit. On the phone, accidental duplicates go unnoticed until the grid is checked. On desktop, a tap that does nothing reads as a broken row. The same action behaves differently on the two platforms.
- **Correction:** show the count as "46 / 80" (or "34 free") in the tag header and in the dialog title ("Add items to farming · 34 free"). In the dialog, put a muted "in tag" mark on rows already in the tag, keep them tappable (a tap adds another copy, as Duplicate does), and use the same rule in the inspector instead of blocking ✓ rows. For a full tag, open the dialog with a one-line note at the top in place of the hint rather than letting the first tap fail.
- **Certainty:** confirmed in render (full-tag dialog, ✓ rules) plus source.

### B5. A new item can't be placed where it should go: it always lands in the first free cell. Medium
- **Location:** `side.rs:264` and `mod.rs:378` (`Op::AddItem` puts it at the first free cell), `grid.rs:190-196` (empty cells are painted only and take no input). On desktop, dragging from the inspector (`Op::AddItemAt`) already does this.
- **Observed:** on the phone, every item added through the full-screen dialog goes to the first free cell. That cell may be row 1 col 1, far from its group, and while the dialog is open the owner can't see where it went. Each item then needs a separate hold and drag, and B1 applies.
- **Consequence:** arranging a new tag of 30 items on the phone takes 30 adds plus up to 30 drags. The game's own layouts are all about position.
- **Correction:** make an empty cell tappable. A tap opens the add dialog targeting that cell ("Add to row 4, col 3"), using `Op::AddItemAt` for the first pick and the following free cells in reading order for the next picks. Keep "+ Add items" for the plain case. On desktop, a click on an empty cell can focus the inspector search with the same target.
- **Certainty:** source-derived (the `AddItemAt` path exists but is reachable only by desktop drag).

### B6. On wide desktops, the grid and the inspector sit about 700 px apart. Medium
- **Location:** `mod.rs:454-460` (inspector pinned to the window's right edge), `grid.rs:168` (cells capped at 80 pt), CentralPanel left-aligned. Shots: `bank-grid-desktop-1920x1080-rs.png` (grid ends at x≈715, inspector starts at x≈1440), `bank-grid-interface-150pct-desktop-1920x1080-rs.png`, 2560x1440.
- **Observed:** a wide empty band separates the grid from the list it is fed from. Dragging an inspector row into the grid crosses roughly 40 % of the screen. The relationship the spec wanted ("tags | grid | inspector") is broken by the gap.
- **Consequence:** longer drags and eye travel on every add. The screen also reads as unfinished (most of the window is empty) while the grid is cut off vertically at smaller heights (B2).
- **Correction:** keep the inspector beside the grid. Lay out rail, grid and inspector as one group capped at the app's max content width and centred (or left-aligned with the inspector immediately right of the grid frame plus SPACE_L). Combined with B2, the grid then grows to the height and the group stays compact.
- **Certainty:** confirmed in render.

### B7. On the phone, the dragged item and its drop target are hidden under the fingertip. Medium
- **Location:** `grid.rs:355-368` (`drag_overlay` is centred on the pointer), `grid.rs:170-173` (the drop cell is the cell under the pointer). Shot: `bank-item-drag-in-progress-phone-412x915-rs.png`.
- **Observed:** the lifted sprite is drawn centred on the touch point. On a 412 dp phone a cell is about 38 dp, smaller than a fingertip, so both the sprite and the highlighted target cell are covered. (Side note: the drop highlight is computed from the previous frame's position, `drag.pos` being updated in `finish_drag` after the grid is drawn. At device frame rates that is harmless, and it explains the mismatch in the shot.)
- **Consequence:** drops near other items are made blind. A wrong cell means an Undo or a second drag, which matters most in a tightly packed 8x10 layout.
- **Correction:** on touch only, draw the lifted sprite offset up by about one cell height (or 32 dp) from the finger, and keep the target cell's gold edge, which then shows around the finger. Optionally, show a small "row r, col c" readout in the tag header during a drag.
- **Certainty:** confirmed in render (overlay position). The occlusion follows from the geometry.

### B8. On the phone, the tag rail takes width from the grid, and tag slots are larger than item cells. Medium
- **Location:** `mod.rs:490-494` (rail `exact_size(TOUCH + SPACE_M)` = 60 pt), `grid.rs:168`. Shots: `bank-grid-phone-412x915-rs.png` (rail slot 48 pt, item cells about 38 pt), `bank-grid-iface125-phone-360x800-rs.png` (rail slot 60 dp, item cells about 27 pt / 34 dp, herb label "TOR" overprinting the letters).
- **Observed:** tags (rarely tapped, never dragged far) get bigger targets than items (constantly tapped and dragged). Raising Interface size enlarges the rail and the text but leaves grid cells the same physical size, because the grid is width-limited.
- **Consequence:** item hit areas of 35 to 41 dp on the main surface, below the 48 dp the rest of the app uses. Interface size doesn't help the part of the screen the owner most likely raised it for.
- **Correction:** size the rail slot to the grid's cell (the game's tag tabs are slot-sized), keeping a 40 dp floor. That frees about 12 to 20 pt for the grid. Accept that cells stay under 48 dp: the game's 8 columns are a fixed constraint, and the hit areas already meet (`grid.rs:249`).
- **Certainty:** confirmed in render (sizes measured from the shots).

### B9. The phone's hint doesn't say how to move items. Low
- **Location:** `grid.rs:148`.
- **Observed:** "Tap an item for its swaps; hold for more." On touch, a hold that moves drags, and a hold released in place opens the menu (`menu.rs:124-130`). Moving, the screen's main action, isn't mentioned. The bank swaps panel's hint does say "hold to drag".
- **Correction:** "Tap: bank swaps. Hold and move: drag. Hold: more." or similar, kept to one line at 360 dp.
- **Certainty:** source (copy).

### B10. On desktop the hint says "Tap", and the bank hints are very small at 100 %. Low
- **Location:** `grid.rs:148` (desktop branch "Tap an item for its bank swaps; hold or right-click…"), `side.rs:30` ("Tap a result to add it, or drag it…"). Shot: `bank-grid-desktop-1920x1080-rs.png` (hint text about 9 px tall).
- **Correction:** desktop wording "Click an item for its bank swaps; right-click a tag or item for more." and "Click a result to add it, or drag it onto the grid." Give the hint the body size rather than the small size, since it is the screen's only instruction.
- **Certainty:** confirmed in render and source.

### B11. On the phone, the bank swaps panel takes a fixed 45 % of the height whatever its content, and scrolls inside it. Low
- **Location:** `mod.rs:470-473` (`SIDE_SHARE 0.45`, min 200). Shots: `bank-item-selected-swaps-panel-phone-412x915-rs.png` (about 800 px of empty panel under "+ New bank swap"), `bank-item-panel-bank-swap-editor-phone-412x915-rs.png` (the editor is cut at the panel's bottom, so "+ New bank swap" sits under an inner scroll).
- **Observed:** with no swaps the panel is mostly empty, while the grid above loses 2 to 3 rows. With the line editor open, the content overflows into a second scroll region next to the grid's. The head has "Close" and the open line has "Done" a few points apart.
- **Correction:** size the panel to its content between SIDE_MIN_H and 45 % (or 60 % while the line editor is open), so the short state returns rows to the grid.
- **Certainty:** confirmed in render.

### B12. On desktop, items have no keyboard path. Low
- **Location:** `ui/bank/*` (no key handling; Swaps has ↑/↓/Del, `swaps.rs:705-708`).
- **Observed:** items can be focused and their menu opened with the menu key, but there is no Delete for the selected item and no keyboard move. Tags do have "Move tag up/down".
- **Correction:** Delete removes the selected item (with the same Undo toast as the menu's Remove). Arrow keys move the selection. Optionally, Alt+arrow moves the item one cell, using `Op::Place`.
- **Certainty:** source-derived.

### B13. Duplicate and add can land off-screen, with nothing to show where. Low
- **Location:** `grid.rs:269` (Duplicate → `Op::AddItem` at the first free cell), `mod.rs:433-435` (the new item is selected gold but not scrolled to).
- **Observed:** if the first free cell is in a row scrolled away (landscape, or with the panel open), the copy appears without any visible change. The Undo toast is the only sign.
- **Correction:** after an add or duplicate, scroll the grid so the new cell is visible (`scroll_to_rect` on its rect), or place a duplicate in the free cell nearest the original.
- **Certainty:** source-derived.

### B14. At Interface size 150 % and above, tag icons look undersized in their slots. Low
- **Location:** tag rail, `grid.rs:42-46` (`SLOT_INSET`, the sprite drawn at 1x). Shots: `bank-grid-interface-150pct-desktop-1920x1080-rs.png`, `-200pct-` (the cape icon fills about a third of its slot, while grid cells use 2x sprites).
- **Correction:** apply the grid's 2x rule (≥ 72 px) to rail slots too, or draw the rail at the item-cell size (B8).
- **Certainty:** confirmed in render.

---

## What works well (keep)

- **It looks like the game's own screen:** icon-only tag tabs on the left, 8 columns of sunken slots at the game's gap, "Choose Option" menus with the target in orange, a dashed "+" slot for a new tag. An OSRS player recognises it at once.
- **The 10-row model is honest.** Drops land only in the game's rows. Items below row 10 are said in plain words, listed under the grid, draggable up, and fixable with one "Move them up" (one Undo). The full-tag refusal names the rule.
- **Gestures are well designed:** with the hold delay, a swipe scrolls and a hold drags. On touch the menu opens on release of a still hold, so hold-and-move drags and hold-and-lift opens the menu, without conflict. Escape or Back cancels a drag first. Hit areas of neighbouring cells meet.
- **State survives undo:** the open tag, rename row, icon picker and selection follow their tag or item by name and position, or close. They never point at another tag (`refresh`, with tests).
- **The bank swaps panel reuses the Swaps line editor** ("The first is the left-click", Available chips, one line per kind). The two screens teach the same model.
- **The desktop inspector** (Add items | Bank swaps tabs, drag from results to a chosen cell) is the right model. It only needs to sit next to the grid (B6).
- **Herb, seed and sapling labels** make look-alike items distinguishable at a glance (`bank-item-panel-new-bank-swap-phone-412x915-rs.png`).

## Top 5 recommendations

1. Auto-scroll the grid (and the tag strip) while dragging near their edges, so any item can reach any of the 10 rows in one gesture (B1).
2. On desktop, fit the grid to the height and keep the inspector next to it, so the whole layout and its source list are in view together (B2, B6).
3. Clear refusals when the tag changes, show a "used / 80" count, and say a tag is full before Add items is opened rather than after the first tap (B3, B4).
4. Let the owner place new items: a tap on an empty cell adds there (`AddItemAt`), and the phone dialog marks items already in the tag with the same rule as the desktop inspector (B5, B4).
5. Make phone drags visible and the cells larger: lift the dragged sprite above the finger, and size the tag rail to the cell size so the grid gets the width (B7, B8).
