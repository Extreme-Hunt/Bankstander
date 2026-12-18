# Bank layout row limit and backup folders

> For agentic workers: use superpowers:subagent-driven-development. One implementer at a time.

**Goal:** (1) bank tag layouts stay within the 10 rows the game supports; (2) each backup is one folder holding its files.

**Spec:** user requests of 2026-12-18 (this plan is the spec; no separate design doc).

## Global constraints
- Never cargo fmt, never `--no-verify`; RED-first; kittest only, never launch the app; never commit Jagex data, account ids or screenshots.
- Push/save never change an unknown or unaccepted file version; backups before writes; all writes atomic; root (Android) commands batched as today.
- No migration code of any kind for old backup names (user ruling, 2026-12-17, confirmed 2026-12-18): the app only knows the new layout and never reads, lists, prunes, converts or deletes old flat backup files. The user moves existing backups himself (Task 3 is dropped).
- `bash scripts/check.sh --strict` at the end of each task.

## Evidence for the row limit
User tests in the game (2026-12-18), bank 1149/1160: a game-made tag "pvm" with its lowest item in row 10 (row index 9) scrolls fully. Moving one item to row index 10 (in our editor) made the game show the tab titled "The Bank of Gielinor" and scroll only to row index 5. The farming tag with runes at row index 10 likewise stops scrolling at row index 7. A game-written older farming tag reached row index 9 at most. So: rows 0–9 (80 cells of 8 columns) are what the game supports.

### Task 1: layout row limit (osrs-formats + editor bank view)
- `osrs_formats::tags::LAYOUT_ROWS: i32 = 10` with the evidence above in its doc comment; a helper giving the items of a tag that lie at row >= LAYOUT_ROWS, and a pure function that moves those items into the first free cells (row-major, rows 0–9), keeping their order, moving as many as fit and reporting how many are left.
- Bank grid: shows exactly LAYOUT_ROWS rows (no extra fill rows below); drops and moves can only land in rows 0–9; "Add items" places into the first free cell within rows 0–9 and, when all 80 cells are taken, refuses with a clear message (no item lost).
- A tag read from a file that already reaches below row 10 shows above the grid: "N items are below row 10, where the game can't show them." with a "Move them up" button (one undo step, marks the tag edited); if not all fit: "…; M still don't fit: remove some items first." Items below row 10 stay visible somehow (e.g. listed under the grid) so they can be dragged up or removed.
- Copy/Save unchanged (no silent rewriting of layouts).
- Tests: formats unit tests; kittests for the 10-row grid, add when full, the warning + Move them up (incl. not enough room), drop limits.

### Task 2: one folder per backup (osrs-sync + editor Backups UI)
- Layout: `<backups>/<account>/<YYYY-MM-DD_HH-MM-SSZ>[_N]/<game file name>` (UTC; `_2`, `_3`… for the same second). A backup set is exactly one folder; its files keep the game's own file names.
- Naming ruling (user, 2026-12-18): `YYYY-MM-DD_HH-MM-SSZ`, UTC, underscores, no spaces, no milliseconds, e.g. `2026-12-18_18-15-47Z`. If that folder already exists, `_2`, `_3`, … is appended (it shouldn't happen; a guard against future bugs).
- Written atomically as a set: files go into a hidden temp folder in the account folder, which is renamed to its final name in one step (both LocalFs and the batched root shell); a leftover temp folder is ignored and cleaned up next time. Ruling (round 2): the rename's own step first writes an empty `.complete` mark in the temp folder; a stale temp folder (older than 10 minutes) holding the mark is finished (renamed to its set's name), one without is removed whole.
- Everything that lists, dedupes ("Already backed up"), restores, prunes (retention incl. "newest backup holding each file kind"), previews ("you will lose backups"), shows ("Last backup", sizes) or deletes backups works per folder. Restore ticks per file inside the folder.
- Old flat files (`<stem>_YYYYmmdd_HHMMSSZ[_N].dat`) are not read, listed, pruned or deleted by the app.
- Delete… ruling (final review I2, replaces the earlier "the whole folder goes" ruling): Delete… removes only the app's own folders in `osrs_backups/<key>/` (set folders holding game files, and set temp folders); every other file and folder is kept, the account folder goes only once empty, and the dialog says "N backups, oldest … newest. M other files and folders are kept."
- Open folder… ruling (final review I1): a folder in `osrs_backups/` is never opened (a Save there would write over a backup); the app says "This is a backup folder. Use Backups › Restore to bring a backup back."
- Perf budgets (root command counts) stay exact; update the numbers only where a folder genuinely needs a command, and say why.
- README/docs describe the new layout.
- Tests: sync unit tests (layout, same-second, atomic temp, retention/dedupe per folder, old flat files ignored), editor kittests for the Backups list and restore.

### Task 3: dropped (user ruling, 2026-12-18)
- No migration script or code: the user moves his existing flat backups into set folders himself. The app ignores old flat files.

### Task 4: close button on every toast (user request, 2026-12-18)
- Every toast (Ok, Failed, Info, with or without an action) has a close "×" at its top right, accessible name "Dismiss notification". Tapping it (or Enter/Space when focused by keyboard) closes that toast at once and never runs its action; auto-hide timing and the other toasts are unchanged.
- The cross is painted small (20 pt) in a `min_touch` hit slot that takes no layout room, so a toast keeps the height of its text and buttons.
- Tests: kittests for close on each kind, the action not run, the others staying, the touch-sized slot and the keyboard.
