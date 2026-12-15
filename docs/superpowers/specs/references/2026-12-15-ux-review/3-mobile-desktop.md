# UX review 3: mobile vs desktop layout

Lens: how each screen behaves at phone (412x915 dp), phone landscape (915x412), laptop (1280x800) and
desktop (1536x864 dp), and whether desktop should get its own layout, an adaptive one, or a separate
shell.

Paths are relative to `crates/bankstander/src/`. Screenshot names are from `shots/`.

**About the screenshots.** The harness runs on Windows, so `widgets::min_touch()` returns the desktop
value (28) in **every** shot, the phone ones included (`ui/widgets.rs:18-24`). On a real Android build,
buttons, tabs and segmented controls are 44 dp tall, so the phone shots make controls look smaller than
they are. On Android the "Add items" picker is also a native dialog (`add_dialog.rs:165`, `show_native`),
not the egui modal in `phone-10`.

---

## 1. What works well

- **The app already adapts in a few places.** The Bank screen moves its item panel to the right of the
  grid from 720 pt and puts it below the grid when narrower (`ui/bank/mod.rs:25-26, 390-400`; compare
  `phone-09` with `desktop-09` / `phone-landscape-09`). The Swaps header puts search and the category
  filter on one row from 720 pt (`ui/swaps.rs:103, 286-296`). It also lets the header scroll away when
  the view is under 480 pt tall, which is landscape (`ui/swaps.rs:105-107, 253-256`). The panel pattern
  needed for a multi-pane desktop layout (`Panel::left/right` + `CentralPanel`) is already in use.
- **Bank cells grow to fill the width on the phone, up to 60 pt each** (`ui/bank/grid.rs:113-114`). Icons
  stay crisp on desktop instead of being blown up.
- **Grid hit areas meet** with no dead gaps (`grid.rs:146`). The hit area of a swap chip grows to a touch
  target without changing how it looks (`ui/swaps.rs:782-783`).
- **Primary actions sit in a bottom action bar** ("+ Add items", "+ New swap", "+ Hide items";
  `widgets.rs:679-686`). This is the right place for one-handed thumb use on a tall phone.
- **The keyboard is handled.** `text_input::keyboard_room` adds scroll room below fields
  (`ui/swaps.rs:265`, `ui/bank/side.rs:97, 232`), and the bank's bottom panel grows above the keyboard
  (`ui/bank/mod.rs:394-399`).
- **Safe areas are handled carefully.** Insets are re-read for a while after rotation, and periodically to
  catch a 180-degree flip (`ui/insets.rs:12-50`). The whole UI is laid out inside the safe rectangle
  (`app.rs:440-444`).
- **Touch and mouse work the same way.** A long press acts as a right-click for the Choose Option menus.
  Android Back becomes Escape and closes the topmost dialog, then goes back to Sync (`app.rs:470-514`).
  Drag works with both touch and mouse, including touch releases that carry no pointer position
  (`ui/bank/mod.rs:107-110`).
- **A test harness renders every scene at four sizes** and checks overflow and target sizes
  (`app_layout_tests.rs:496, 551, 598, 976`). This makes an adaptive layout much safer to build than in a
  typical egui app.

---

## 2. Findings

### High

**H1. Swaps uses the width of a desktop window poorly: phone density on a monitor, and editing happens
in place in a long list.**
Evidence: `desktop-05`, `laptop-05`, `desktop-06`, `desktop-07`. Each line has a name row, a chip row
and an Edit button on its own row, about 122 dp per line. That is the same density as the phone
(`phone-05`): about 5 of 150 lines are visible at 1536x864. The chips fill the left 15-35% of the width,
and the rest of the window is empty. Edit mode (`desktop-06`) and "New swap" (`desktop-07`) expand
inside the list and push everything else down. On desktop, the natural pattern is a dense list on the
left with the editor on the right. Code: one vertical `ScrollArea` with no width branch
(`ui/swaps.rs:245-268`). Only the header looks at width (`:286`).

**H2. The Bank grid fills about a third of a desktop window. The rest is empty, or a side panel far from
the selected cell.**
Evidence: `desktop-08` (the grid ends at x≈690 of 1920 px), `desktop-09` (the side panel starts at
x≈1495, so about 800 px of empty space separate the selected cell from its panel), `laptop-08`. The cap
`clamp(20.0, 60.0)` (`ui/bank/grid.rs:114`) is right for icon crispness, but nothing uses the space it
frees. With no item selected there is no panel at all, so desktop users get no persistent item picker,
tag info or hover details. "Add items" opens a centred modal that covers the grid (`desktop-10`), so you
can't see items land in the tag. On a wide screen the picker can sit next to the grid and stay open.

**H3. The phone's daily task, Pull / Push, is below the fold.**
Evidence: `phone-01` shows only "Open for editing" and four accounts. The SYNC panel with Pull / Push
only appears after scrolling (`phone-01b`). Each account uses 3 rows of buttons, about 150 dp
(`ui/sync/mod.rs:1851-1884`, where `delete_row` puts Delete on a separate row). The section order is fixed
for every platform: editing, then actions, then status (`ui/sync/mod.rs:1672-1676`). On a 915 dp phone,
the actions you use every day sit below actions you rarely use and that can't be undone (Delete…).

**H4. Desktop has no keyboard layer, and Save can only be reached from the Sync tab.**
Evidence: the only keys the app handles are BrowserBack and Escape (`app.rs:476-507`). There is no
Ctrl+S, Ctrl+F (search), Ctrl+Z, Delete key on a selected bank cell, arrow keys in the grid, or Ctrl+1..4
for tabs. The top bar's "1 unsaved" is a plain label, not a button (`app.rs:390-395`, every screenshot).
To save a bank edit you switch to Sync and find Save. A desktop user reaches for Ctrl+S first, and a phone
user wants Save next to the edit.

### Medium

**M1. Touch targets are 44 dp on Android, below the 48 dp Material guideline. Bank cells are about
38-41 dp.**
`theme::TOUCH = 44.0` (`ui/theme.rs:72`), used for `interact_size` (`theme.rs:237`). The bank step on a
412 dp phone is about 41 pt, so cells are about 38 pt (`grid.rs:114`, `phone-08`). For the cells this is
the price of the game's 8 columns, and acceptable, because the hit areas meet. Buttons, segmented
controls and tag strip items (`grid.rs:23`) could reach 48 at no cost on the phone. The top tabs look
about 30 dp in the shots, but they are 44 on device (see the note at the top).

**M2. Navigation sits at the top, out of thumb reach, while the primary action is at the bottom.**
`phone-*`: the four tabs and the unsaved count are in a top bar (`app.rs:552`). On a 915 dp-tall phone held
in one hand, the top quarter is the hardest to reach, and Back only goes to Sync (`app.rs:508`).
Switching between Swaps and Bank, which happens often, is a stretch. A bottom navigation bar on compact
widths, with the action bar above it, would fix this.

**M3. Full-width elements are stretched on desktop.**
`desktop-05/08/11`: "+ New swap", "+ Add items" and "+ Hide items" are 1890 px-wide buttons
(`primary_button_wide(ui, …, available_width)`, `ui/swaps.rs:246-247`, `ui/bank/mod.rs:377-378`,
`ui/ground.rs:137-138`). In `desktop-11` each Ground row's Remove button is about 1750 px from its name,
which is hard to scan and makes misclicks on the wrong row easy. In `desktop-01` the Sync panels are
full width while their content stays in the left 530 px. Nothing limits line length or content width.

**M4. Phone landscape loses about 22% of its height to chrome, and the content barely fits.**
The top bar is about 43 dp and the action bar about 46 dp, out of 412 (`phone-landscape-*`). Swaps shows
about 1.5 lines before the header scrolls away (`phone-landscape-05`). Guided add shows two option rows
(`phone-landscape-07`). The Bank tag strip is cut off, hiding "+" (`phone-landscape-08`). The grid hits
the 60 pt cap, so only about 4.5 rows fit. In landscape the action could move into the top bar, which
frees the bottom bar's height.

**M5. Breakpoints are ad hoc and repeated in each screen; there is no shared size class.**
`WIDE = 720` (`ui/bank/mod.rs:26`), `WIDE_HEADER = 720` (`ui/swaps.rs:103`), `SHORT_VIEW = 480`
(`ui/swaps.rs:107`), the grid clamp 20-60 (`grid.rs:114`), dialog width ≤528 (`widgets.rs:694`), search
`min(320)` in two places (`ui/swaps.rs:284`, `ui/ground.rs:101`). The desktop window opens at 1000x720
and has no minimum size (`lib.rs:62-65`), so a user can drag it narrower than the phone layout was
tested for. Each new screen picks its own numbers.

**M6. Desktop mouse affordances are thin.**
There are no hover tooltips anywhere (no `on_hover_text` in `src/`). A bank cell's name is only shown
after a click opens the side panel, and grey placeholder cells show only an id (`desktop-08`). The bank
has no multi-select (Shift/Ctrl+click, or a rubber band) for moving or removing several items. You
can't drag from the picker into the grid, and you can't drag a whole tag's items across. Right-click
menus exist, which is good. The swaps hint says "Tap an option…" on desktop as well (`ui/swaps.rs:299`).

### Low

**L1.** On desktop, Sync puts each account's Delete… button on its own row even though there is room
beside the others (`desktop-01`, `ui/sync/mod.rs:1880-1884`). This makes the list twice as tall as it
needs to be.
**L2.** The bank's bottom panel on the phone covers the lower 45% of the grid (`phone-09`,
`ui/bank/mod.rs:398`). If the selected cell is in a lower row it scrolls under the panel, and the grid
does not scroll to keep it in view.
**L3.** The Ground list could be denser on desktop: 2-3 columns, or name and Remove side by side in a
narrow column (`desktop-11`).
**L4.** The editor and "Done" open in the middle of the list (`desktop-06`), and the button rows
"Delete line" and "Done" are mixed into the line's header. On desktop, Enter/Escape for Done and Cancel
would be expected.

---

## 3. Options

### Shared size classes (used by B and C)

| class    | width (pt)  | devices                                         |
|----------|-------------|-------------------------------------------------|
| Compact  | < 600       | phone portrait                                  |
| Medium   | 600 – 1023  | phone landscape, small or narrow desktop window |
| Expanded | ≥ 1024      | laptop, desktop                                 |

Add a height flag `short = height < 480` for landscape (the one in `ui/swaps.rs:107`, made shared). Work
out the class once in `App::layout` (`app.rs:548`) from `ui.available_rect_before_wrap()` and pass it
down, instead of having each screen test `available_width() >= 720`.

---

### Option A: keep one layout and polish it. Effort: S

Everything stays one column. You add a content width cap, desktop sizing and a keyboard layer.

```
DESKTOP Swaps (A)                                  DESKTOP Bank (A)
+--------------------------------------------------------------+   +----------------------------------------------------------+
| [Sync][Swaps][Bank][Ground]   1 unsaved [Save ^S]            |   | [Sync][Swaps][Bank][Ground]          1 unsaved [Save ^S] |
|          +----------------------------------------+          |   |      +----+-------------------------+----------------+    |
|          | Entry | Alt    [search____] [All|Wd|..]|          |   |      |tag | Farming 46               | (item panel    |    |
|          | [i] Ardougne cloak 4   [Farm Tele]  ✎  |          |   |      |tag | [][][][][][][][]         |  only when     |    |
|          | [i] Avantoe            [Deposit-All] ✎ |          |   |      |tag | [][][][][][][][]         |  selected,     |    |
|          | [ ] Baker   [Talk-to][Trade]         ✎ |          |   |      | +  | ...                      |  now adjacent) |    |
|          | ... (Edit inline, one row per line)    |          |   |      +----+-------------------------+----------------+    |
|          |                    [ + New swap ]      |          |   |                          [ + Add items ]                 |
|          +----------------------------------------+          |   +----------------------------------------------------------+
+--------------------------------------------------------------+
  content capped at ~960 pt, centred                                  the grid, side panel and bar sit in one centred column

PHONE Swaps (A) = today, plus: Edit as an icon on the chip row      PHONE Bank (A) = today
+------------------------+                                         +------------------------+
| Sync Swaps Bank Ground |                                         | Sync Swaps Bank Ground |
| [search] [All|Wd|Dp..] |                                         |tag| [][][][][][][][]   |
| [i] Ardougne cloak 4   |                                         |tag| [][][][][][][][]   |
|  [Farm Teleport]     ✎ |                                         |   | ...                |
| [i] Avantoe            |                                         |---- item panel 45% ----|
|  [Deposit-All]       ✎ |                                         |                        |
| [   + New swap      ]  |                                         | [   + Add items     ]  |
+------------------------+                                         +------------------------+
```

Changes:
- Cap the content width at about 960 pt and centre it on Expanded windows. The action bar button gets a
  maximum width, about 360 pt (fixes M3).
- Show the Swaps Edit button as a ✎ at the end of the chip row instead of its own row. This applies on
  all sizes and roughly halves line height (helps H1 a little).
- Put Delete… on the same row as an account's other buttons when they fit (L1). Move the SYNC panel
  above the account list on the phone (H3).
- Add Ctrl+S, Ctrl+F and Ctrl+1..4, and make "N unsaved" a button that saves or goes to Sync (H4).
  Add hover tooltips on bank cells (M6).
- Raise `TOUCH` to 48 (M1).

Trade-offs: cheap, low risk, and consistent with the spec ("Desktop and mobile share one layout that
adapts to the width", design spec §Look). Desktop stays a big phone: one list, editing in place, no
master-detail. This fixes the waste but doesn't use the width.

---

### Option B: adaptive layout with breakpoints. Effort: M. **Recommended**

Same screens, same state types, same widgets. At Expanded (and partly Medium) a screen shows two or
three panes with egui `Panel::left/right` + `CentralPanel`. At Compact, a bottom navigation bar replaces
the top tabs.

```
DESKTOP Swaps (B, Expanded ≥1024): list | editor
+--------------------------------------------------------------------------------------------+
| [Sync][Swaps][Bank][Ground]                                  1 unsaved  [Save  Ctrl+S]     |
+-------------------------------------------+------------------------------------------------+
| Entry | Alt                               |  Battlestaff · Deposit         [Delete line]   |
| [search swaps______] [All|Wd|Dp|Sh|NPC|It]|  ---------------------------------------------- |
| 150 of 150 lines                          |  ≡ Deposit-All          ⤓  ✕   <- left-click   |
| [i] Ardougne cloak 4   Farm Teleport      |  ≡ Deposit-5            ⤓  ✕                   |
| [i] Avantoe            Deposit-All        |  ≡ Deposit-10           ⤓  ✕                   |
| [ ] Baker              Talk-to · Trade    |  ≡ Deposit-X            ⤓  ✕                   |
| [ ] Banker             Bank · Talk-to ·…  |  ≡ Wield                ⤓  ✕                   |
|>[i] Battlestaff        Deposit-All · …  < |  Available: [Examine] [+ custom]               |
| [i] Battlestaff        Buy 50 · Buy 1 · … |                                                |
| ... ~20 lines visible, one row each       |  (empty state: "Pick a line, or + New swap";   |
| [+ New swap]  (button in the list header) |   New swap opens its guided form HERE)         |
+-------------------------------------------+------------------------------------------------+
  list pane ~420-520 pt, resizable; ↑/↓ moves the selection, Enter edits, Del deletes, Esc = Done

PHONE Swaps (B, Compact <600): today's list, editor as a full-screen page
+------------------------+        +------------------------+
| Entry | Alt            |  tap   | ← Battlestaff   [⋮]    |
| [search_____________]  |  ───►  | ≡ Deposit-All    ⤓ ✕   |
| [All|Wd|Dp|Sh|NPC|It]  |  ✎     | ≡ Deposit-5      ⤓ ✕   |
| [i] Ardougne cloak 4   |        | ≡ Deposit-10     ⤓ ✕   |
|  [Farm Teleport]    ✎  |        | ...                    |
| [i] Avantoe            |        | Available: [Examine]   |
|  [Deposit-All]      ✎  |        |                        |
| [   + New swap      ]  |        | [      Done        ]   |
|------------------------|        |------------------------|
| Sync  Swaps  Bank  Grd |        | Sync  Swaps  Bank  Grd |   <- bottom nav, thumb reach
+------------------------+        +------------------------+
  (Back closes the page, as it closes dialogs today)

DESKTOP Bank (B, Expanded): tags | grid | persistent inspector
+--------------------------------------------------------------------------------------------+
| [Sync][Swaps][Bank][Ground]                                  1 unsaved  [Save  Ctrl+S]     |
+----+-------------------------------------+-------------------------------------------------+
|tag | Farming  46 items      [Tag ⋮]      |  [ Add items ] [ Bank swaps ]   <- inspector tabs|
|tag | [][][][][][][][]                    |  [search items_____________]                    |
|tag | [][][][][][][][]    cells 60 pt,    |  [▣] Ranarr seed        5295  (drag → grid)     |
|tag | [][][][][][][][]    hover = name    |  [▣] Ranarr weed         257                    |
|tag | [][][][][][][][]    tooltip         |  [▣] Grimy ranarr weed   207                    |
| +  | ...                                 |  ---------------------------------------------- |
|    | Shift/Ctrl-click = multi-select;    |  Selected: Magic secateurs                      |
|    | Del removes; drag moves all         |   No bank swaps yet.  [+ New bank swap]         |
+----+-------------------------------------+-------------------------------------------------+
   grid column = 8*60 + frame, centred in its pane; inspector ≥ 360 pt, takes the rest

PHONE Bank (B, Compact): today's layout, bottom nav added
+------------------------+
|tag| Farming 46         |
|tag| [][][][][][][][]   |
|tag| [][][][][][][][]   |
| + | ...                |
|---- item panel 45% ----|   (unchanged; Add items stays the native dialog)
| [   + Add items     ]  |
|------------------------|
| Sync  Swaps  Bank  Grd |
+------------------------+

MEDIUM (600-1023, phone landscape / narrow window): today's Bank `WIDE` layout (side panel at
right); Swaps is list-only like Compact, but the editor opens as a right pane at ≥ 840 pt.
Landscape + short: the action button moves into the top bar, no bottom bar.
```

Sync at Expanded: two columns. The left one holds "Open for editing", Save/Discard and the account
table, with one row per account (name, Game folder, Copy, Backups, Remove, Delete). The right one holds
Sync (desktop: folder; phone: Pull/Push), backups and retention, item list/fonts/menus, display, and
the log. At Compact, the SYNC panel moves above the accounts (H3).

How hard this is in egui:
- **Bank, S.** It already has `Panel::right` at `WIDE`. Change it to Expanded and make the panel
  persistent, with Add items embedded as the panel's first tab instead of a modal. The list widget
  (`ui/picker.rs`) already renders into any `Ui`. Hover tooltips are one `on_hover_text` call per cell.
  Multi-select is the larger part: `selected: Option<usize>` becomes a set, and `Op` gets a batch
  variant (`ui/bank/mod.rs`, `bank_state.rs`).
- **Swaps, M.** The edit state is already per line (`LineEditor.editing: Option<usize>`,
  `ui/swaps.rs:643-678`), and the option list is its own widget (`OptionList`, `:501`). At Expanded:
  `Panel::left("swaps-list").resizable(true)` holds the existing header and line list, drawn densely
  with name and chips on one row, and `CentralPanel` draws `OptionList` for `editing` or the `NewSwap`
  form. At Compact, `editing.is_some()` draws a full-screen page instead of the list. Back is already
  routed through Escape (`app.rs:475-497`).
- **Sync, S-M.** `ui.columns(2, …)` or two `Panel`s inside the scroll area. The section functions are
  already separate (`editing_section`, `actions_section`, `status_section`…, `ui/sync/mod.rs:1672-1748`),
  so this is mostly calling them in a different order and container.
- **Bottom nav at Compact, S.** Move `screen_bar` from `Panel::top` to `Panel::bottom` *below* each
  screen's action bar. egui stacks panels in declaration order, so declare the nav first.
- **Shared size classes and a keyboard layer, S.** One `SizeClass` enum in `ui/`, plus
  `ctx.input_mut(|i| i.consume_shortcut(...))` in `App::layout`.
- **Tests.** The four-size harness (`app_layout_tests.rs:976`) already exists. Add Expanded-only scenes
  (list+editor, grid+inspector) and keep the existing phone assertions.

Trade-offs: the most benefit for the effort. Phone behaviour stays as it is (the user's main device), and
it matches the spec's "one layout that adapts to the width". Costs: two code paths per screen in Swaps
(page vs pane), and more test scenes. Keyboard focus between panes needs some care in egui (Ctrl+F
should focus the right search field). This is an evolution, so it can ship screen by screen: Bank first
(smallest), then Swaps (biggest gain), then Sync.

---

### Option C: ground-up redesign with separate phone and desktop shells. Effort: L

Two shells over shared state (`session.rs`, `swaps_state.rs`, `bank_state.rs`, `drafts.rs`). Each shell
has its own navigation model and screen compositions.

```
DESKTOP shell (C)
+--------------------------------------------------------------------------------------------+
| File  Edit  View  Account                               Test Main · u0 copy ▾   ● 1 unsaved |
+-----------+--------------------------------------------------------------------------------+
| ACCOUNTS  |  Swaps ▸ Entry                                       [search] [filters ▾]      |
| ▸ Main u0 |  +------+---------------------+----------------------+------------------------+ |
|   Alt u10 |  | icon | Target              | Left-click           | Other options (order)  | |
|           |  |  🧥  | Ardougne cloak 4    | Farm Teleport        | —                      | |
| EDIT      |  |  🌿  | Avantoe             | Deposit-All          | —                      | |
|  Swaps    |  |      | Banker              | Bank                 | Talk-to, Collect       | |
|  Bank     |  +------+---------------------+----------------------+------------------------+ |
|  Ground   |  sortable table, multi-select rows, inline cell edit, Ctrl+Z undo stack,       |
| SYNC      |  diff against the game copy, compare two accounts side by side                 |
|  Backups  |                                                                                |
+-----------+--------------------------------------------------------------------------------+
  Bank: tags | grid | inspector as in B, plus a second grid to compare or copy tags between accounts

PHONE shell (C)
+------------------------+      +------------------------+
| Main u0 ▾    ● Save    |      | ← Farming        ⋮     |
|------------------------|      | [][][][][][][][]       |
|  [ Pull ]  [ Push… ]   |      | [][][][][][][][]       |
|  Last pull 10:42       |      | ...                    |
|  ----- Recent -----    |      |                        |
|  Swaps: 150 lines   >  |      |              ( + )     |  <- FAB
|  Bank: 6 tags       >  |      |------------------------|
|  Ground: 97 hidden  >  |      | Home Swaps Bank Ground |
|------------------------|      +------------------------+
| Home Swaps Bank Ground |
+------------------------+
  task-first home (Pull → edit → Push), stacked pages, Save in the app bar everywhere
```

Trade-offs: each platform gets its best UI. On desktop that means tables, an account switcher, undo,
and side-by-side comparison. On the phone it means a task-first home. But every screen exists twice,
the test harness doubles, and behaviour can drift between the shells. That is a lot for a
one-maintainer app whose main user is on the phone. In egui, "separate shell" is really just a
different composition of the same `Ui` code, so most of what C offers can be added to B piece by piece.

When C is right:
- desktop becomes a primary platform for other players, for example as a RuneLite companion, or
- the feature set grows into multi-account work: compare or copy swaps and tags between accounts,
  bulk edits, history and undo, where a table plus sidebar beats a phone pattern.

---

## Recommendation

**Option B: an adaptive layout with three shared size classes**, built screen by screen:

1. **S: groundwork and fast wins.** A shared `SizeClass`. Ctrl+S / Ctrl+F / Ctrl+1..4, and a
   clickable "N unsaved" that saves. On Compact, move SYNC above the accounts. Cap the action bar button
   width. Hover tooltips on bank cells. `TOUCH` 48.
2. **S: Bank at Expanded.** A persistent inspector with Add items embedded as a tab (no modal), and drag
   from the picker into the grid.
3. **M: Swaps at Expanded.** List and editor panes; at Compact, the editor becomes a full-screen page.
   A dense one-row line layout on all sizes.
4. **S-M: Sync at Expanded.** Two columns and an account table. **S:** bottom nav at Compact.
5. Later: multi-select in the bank grid, and undo.

**When the others are right:**
- **A:** if desktop stays an occasional fallback for the one user and the time should go to phone
  features. Do step 1 of B and stop there.
- **C:** if desktop gets its own audience, or the app becomes a multi-account workbench (compare, bulk
  edit, undo history). Even then, start from B's panes, because C's desktop shell is mostly B plus a
  sidebar, tables and an undo stack.
