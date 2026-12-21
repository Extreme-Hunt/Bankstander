# bankstander UI/UX review (fresh look), 2026-12-21

Method: the flawless-ui-ux review guide. Read-only. Evidence: 419 headless renders (egui_kittest) of every screen and state at phone 412x915 (some 360x800 and landscape) and desktop 1920x1080 / 1280x800, in both fonts, listed in [catalogue](2026-12-21-ui-ux/catalogue.md); source reading; contrast measured from the theme constants. Four area reviews hold every finding with location, consequence, correction and certainty: [Bank](2026-12-21-ui-ux/bank.md), [Swaps and Ground](2026-12-21-ui-ux/swaps-ground.md), [Accounts, Settings, Backups](2026-12-21-ui-ux/accounts.md), [Cross-cutting](2026-12-21-ui-ux/cross-cutting.md).

Not observed: a real phone (insets, soft keyboard, native Android dialogs, touch feel), keyboard focus and screen-reader output (source only), the game's own handling of some lines (marked where it matters).

Totals: 1 High, 24 Medium, 40 Low. Decisions the user already made (font, live editing, sunken cells, hold delay, 10-row limit, backups model…) were reviewed for cost, not re-litigated.

## Overall verdict

The app is in good shape: every text role passes WCAG AA on the fill it's drawn on (enforced by unit tests), touch targets are consistently finger-sized, states and refusals are explained in plain words, and the RS identity serves the content. The problems cluster in four places: dragging in the bank on short screens, a few screens that make a wrong or ambiguous claim (left-click marker, the account chip, ×), list screens that are slow to scan or dead-end on zero results, and a desktop composition that spreads related things a screen apart.

## Priority 1: wrong or ambiguous claims, and a blocked task

| # | Where | Issue | Correction |
|---|---|---|---|
| B1 (High) | Bank, phone landscape, swaps panel open, desktop 1280x800, below-row-10 list | Nothing scrolls during a drag, so an item can't reach a row out of view in one move | Auto-scroll when the dragged item nears the grid's top/bottom edge |
| SG-2 | Swaps, mixed bank line (Bird nest in the user's own file) | Labelled "Bank · Withdraw" but the left-click marker sits on Deposit-All; absent from the Deposit filter | Mark the first option of the labelled menu; give mixed lines both filters / a "Deposit + Withdraw" label; don't rewrite the line |
| ACC-M1 | Session bar, 360 dp at 110–125 % | Chip cuts the profile first ("Test Main · Pers…", "Test…"), so Personal/Work copies are indistinguishable while Save acts on them | Keep the profile, truncate the name |
| ACC-M2 | Session bar with a snapshot/folder open | Shows the live account's label; no card marked; details say "No account open" | Own chip label and card marker for non-live sessions |
| SG-1 | Swaps line editor | × reads as "remove from the game" ("Available", toast "Removed …"), but it means "back to the game's order" | Note under the rows; rename "Available" → "Not listed (game's order)"; × named "Unlist"/"Back to game order" |

## Priority 2: efficiency of the main tasks

Bank:
- B5/B4: new items always land in the first free cell and the phone dialog covers the grid → tap an empty cell to add there (the add-at-cell code exists); show "used / 80"; mark items already in the tag.
- B7: the dragged sprite is drawn under the fingertip → lift it above the finger.
- B8: tag rail slots are bigger than item cells and steal grid width → size rail slots to the grid cell.
- B3: "This tag is full" stays red after switching tags → clear on tag change.

Swaps and Ground:
- SG-3: zero results is a blank page with "0 of 150 lines" → message + Clear + "+ New swap for "<query>"".
- SG-8: every option is a 48 dp chip; 150 lines ≈ 19 phone screens → a denser read-only row per line, chips only in the editor.
- SG-4/SG-6: New swap suggests only items; Ground's add offers an exact name that matches nothing first; duplicate check case-sensitive → suggest NPCs/objects too, warn on unknown names, case-insensitive duplicates.
- SG-7: Ground's 97 names in file order across three desktop columns; a new name lands out of view → alphabetical, one reading order, scroll to the added name.
- SG-5: no way to start Shift-click swaps when entryswapsalt.dat is missing → offer "Start Shift-click swaps".

Accounts, Backups, changes:
- ACC-M3/L2: Backups rows are bare timestamps in a different format from "Last backup" → one short local format, what made the set (Save/Copy/Back up now/Restore), "same as now" per file, a visible Restore label.
- ACC-M4/M6: the "• n changes" sheet shows counts and offers only Discard, then asks again by file name → area lines that jump to their screen, Save beside Discard, one confirmation, one vocabulary (areas, not files; "changes" everywhere).

## Priority 3: desktop composition

- Cross M2: the window opens at 1000x720, just under the 1024 desktop layout → open at ~1280x800.
- Cross M3, B2, B6: on wide screens the bank grid and its panel sit 700–1350 px apart; the grid is sized by width so its 10 rows don't fit → fit the grid to height, keep panel next to it; empty detail panes get an action, not a tiny hint.
- ACC-M5: Game folder and Backups folder are at the bottom of Settings under a growing Results log; "Open Settings" doesn't scroll there → setup first, Results last.
- Cross M1: at Windows 125/150 % the pixel font is soft and the Settings note promises a fix that doesn't help → correct the note; suggest Noto Sans or a crisp step.

## Priority 4: polish (Low)

One copy pass ("Tap" on desktop, "right-click" on phone, "…" on items that open dialogs, "Choose Option" heading on non-game menus, menus naming their object, "Missing entryswapsalt.dat" as a fault); date/time formats unified; distinct keyboard focus ring and tooltips with Ctrl+S/Ctrl+Z/Ctrl+1–4; disabled Save contrast; gutters/right edges aligned; an application icon; toasts announced to screen readers on desktop. Full list in the area files.

## Keep

Measured AA contrast with tested rules; plain-language refusals that say what to do; finger-sized targets; sunken bank cells and RS identity; live-first editing with backups and drafts; per-area hold delay; the 10-row warning flow; Ground's empty states (the model for Swaps).

## Proposed batches

1. Correctness of claims and the blocked drag: B1, SG-2, ACC-M1, ACC-M2, SG-1.
2. Bank efficiency: B3, B4, B5, B7, B8.
3. Swaps and Ground lists: SG-3 to SG-8.
4. Backups and changes clarity: ACC-M3, M4, M6, L2.
5. Desktop composition: cross M1–M3, B2, B6, ACC-M5.
6. Copy and polish pass: the Lows.
