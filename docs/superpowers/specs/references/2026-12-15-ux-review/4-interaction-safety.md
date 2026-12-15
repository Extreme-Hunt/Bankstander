# 4. Interaction, feedback, safety and accessibility review: bankstander

Scope: state and feedback, destructive actions and confirmations, edit interactions, empty, loading
and error states, and accessibility. Evidence comes from the screenshots in `shots/` (named without
the folder) and from code under `crates/bankstander/src/` (paths relative to that folder).
Ratings: **High**: users get confused, make mistakes or lose time. **Medium**: noticeable friction
or risk. **Low**: polish.

---

## 1. What works well

- **Unsaved work is hard to lose by accident.** Drafts are written every 30 s while edits are
  unsaved, when the Android activity pauses and when the desktop window closes (`drafts.rs:5-12`,
  `app.rs:318-328`, `app.rs:416-421`). The start-up question handles a source that has changed
  since, has gone or can't be read, and a draft that would replace other open edits
  (`ui/sync/dialogs.rs:452-515`). This is better than most desktop editors.
- **Every write is backed up first, and the confirms say so.** Save, Push, Pull and Restore all
  back up files before replacing them (phone-02, phone-04, `ui/sync/mod.rs:1354`, `:1107`, `:248`).
  Retention lists exactly which backups it will delete (`dialogs.rs:301-342`).
- **Delete is properly tiered.** "Delete permanently" lists every folder and file, needs the
  "I understand this can't be undone" tick, uses a red button, and opens with Cancel focused so
  Enter cancels (`dialogs.rs:348-400`, `widgets.rs:853-861`). Remove ("hide from the app") is
  separate and can be reversed (Bring back).
- **The state model is careful.** Pull and Push first check for files changed since the last sync
  (`mod.rs:1042-1083`). Delete, Remove and Restore are refused while the account has unsaved
  edits. Edits made while a save runs are kept and reported (`mod.rs:1444-1466`, `EDITED_WHILE_SAVING`).
  An edit marks a file unsaved only if the bytes really change (`swaps.rs:163-177`, `bank/mod.rs:298-361`).
- **Back and close behave well.** Android Back closes the topmost modal, popup or menu first, then
  goes to Sync, then sends the app to the background, and never discards anything
  (`app.rs:470-514`). Closing the desktop window during a job waits for the job to finish
  (`app.rs:455-468`).
- **Touch targets are 44 dp or more**, and tests enforce it (`widgets.rs:18`,
  `app_layout_tests.rs: account_controls_are_touch_sized`). The long-press "Choose Option" menu is
  a familiar RuneScape idiom, and releasing a hold is never treated as a tap (`widgets.rs:986-1030`).
- **Many controls have screen-reader names.** Custom widgets set `WidgetInfo`, and account buttons
  carry full names ("Open Test Main · u0 copy", "Delete …") through `button_named`
  (`mod.rs:1862-1870`). The tests query widgets by role and label, so the names are kept up.
- **Text contrast is good.** Body text on a panel is 9.7:1, label text on the background 8.0:1,
  muted text on a panel 4.9:1, gold 7.7:1, danger red on a panel 5.0:1, OK green 7.1:1.

---

## 2. Findings

### High

**H1. On a phone, flicking the bank grid or the swaps list probably drags items and chips instead of scrolling.**
Bank items and swap chips sense click and drag (`ui/bank/grid.rs:152`, `widgets.rs:219`). In egui,
a ScrollArea does not scroll by dragging when the widget under the finger takes the drag. On the
bank grid, a flick that starts on an item ends in `Op::Place` wherever the finger lifts inside the
grid (`grid.rs:178-179`, `grid.rs:228-232`): the item silently moves to another cell and the file
is marked unsaved. On the Swaps screen (phone-05), chips and Edit buttons cover much of the list,
and a flick that starts on a chip drags the chip; a sideways slip onto a neighbouring chip reorders
the options (`swaps.rs:836-844`). The tests cover drags and long presses but never a scroll that
starts on an item (`app_bank_tests.rs:378`, `app_ui_tests.rs:270`). **Verify on the device.** If
confirmed, this is the most likely source of accidental edits, on the most common gesture.

**H2. There is no undo, and several one-tap edits destroy or change data.**
- In the swaps view, a tap on a chip immediately deprioritises it, which changes the file
  (`swaps.rs:845-846`, phone-05 hint "Tap an option to deprioritise it").
- "Delete line" sits next to "Done" with no confirm (`swaps.rs:789-794`, phone-06). Removing the
  last option deletes the line without saying so (`swaps.rs:807-810`).
- On the Ground items screen, every row has a "Remove" button that removes the name at once
  (`ground.rs:215-234`, phone-11). The list scrolls under the finger, so a misplaced tap is easy.
- A bank item's long-press "Remove" acts at once (`grid.rs:167-173`).

The only recovery is **Discard**, which drops every unsaved edit to all files. Feedback is weak
too: the top bar counts *files*, not edits (`app.rs:391-394`). After the first edit it says
"1 unsaved", and the 2nd to 50th edits change nothing on screen (phone-05 through phone-11 all show
"1 unsaved"). Deleting a bank tag does ask first (`bank/mod.rs:430-441`), so similar losses are
handled inconsistently.

**H3. The edit screens don't say which account is being edited, and Save is only on Sync.**
The account and copy being edited ("Test Main · u0 copy") appear only in "Open for editing" on
Sync (`mod.rs:1781`). The Swaps, Bank and Ground screens show only "1 unsaved" in the top bar
(phone-05, 08, 11). The project assumes several accounts (u0 and u10, mains and alts, phone-01), so
editing the alt's bank tags while thinking it is the main's is a realistic mistake. Saving means
going to the Sync tab every time, and the "1 unsaved" label can't be tapped
(`app.rs:393-394`: a plain `Label`).

**H4. Progress and errors appear where the user isn't looking.**
The spinner ("Pulling…", "(grant the root prompt if asked)") and `self.error` are drawn at the
**top of the Sync scroll area** (`mod.rs:1653-1666`). Pull and Push sit below the account list
(phone-01b), so on a phone the user who presses them has scrolled the spinner off screen. They only
see every button turn grey.
- A concrete case: "Push…" with no target account sets `self.error = "No accounts were found to
  push to…"` (`mod.rs:1028`), which is drawn off screen above. The button seems to do nothing.
- Results appear at the **bottom** of the screen, below Item list, Display and Keep backups
  (`mod.rs:1746-1747`). The view scrolls there (`mod.rs:2181-2183`), which pulls the user away from
  where they were.
- On the Swaps, Bank and Ground screens there is no sign of a running job, a finished job or a
  failed one. The desktop shows a job label in the top bar only when the user tries to close the
  window (`app.rs:387-389`).

### Medium

**M1. The push confirm is a wall of text (phone-04).** Pushing to 4 accounts lists 12 lines of the
form "copy -> account: file" (`mod.rs:1109-1117`). The lines that matter, "Unsaved changes … are
not included" and "X changed in the game since the last sync; pushing replaces those changes", get
lost among them. The default (primary) button is "Save and push". The push dialog also starts with
every account ticked (`mod.rs:1026`, phone-03). Picking one account's copy as the source therefore
defaults to overwriting **all** accounts, the source's own included.

**M2. Confirm and danger styling don't follow the risk.**
- **Discard** cannot be undone and also deletes the draft (`dialogs.rs:428-431`). It uses the
  ordinary confirm with a gold *primary* "Discard" button and no focus on Cancel (`mod.rs:1335-1345`).
  "Discard and open" is the same (`mod.rs:924-930`). Bank "Delete tag" also uses a primary button
  (`bank/mod.rs:438`).
- **Remove…** can be reversed, yet asks for a confirm. Delete line can't be reversed within the
  session, yet doesn't.
- **Save** is enabled when nothing has changed (`mod.rs:1804`, `primary_if(ui, idle, "Save")`), and
  its confirm says "Nothing has changed, so nothing will be written" (`mod.rs:1352`). When the
  session can't be encoded, the confirm says "Can't save: …" but still shows an **enabled Save**
  button, because `confirm_choice` always passes `can_confirm = true` (`mod.rs:1351`,
  `widgets.rs:719-733`).
- Save always asks, even for a copy in `current/`, which is backed up and never touches the game.
  That is one more tap on the most frequent action.

**M3. Red "Delete…" buttons dominate the account list.** Each account row gets a red danger button
on its own line (`dialogs.rs:171-182`). With four accounts, the four red buttons are the loudest
things on Sync (phone-01, laptop-01, desktop-01), louder than Save and the "open" actions people
use daily. The extra row also roughly doubles each account's height on a phone.

**M4. Android Back skips the modes inside a screen.** Back only closes egui modals and popups
(`app.rs:482`). Swaps edit mode (phone-06), the New swap panel (phone-07), the bank side panel
(phone-09), the tag rename row and the "+ custom" field are not modals, so Back switches to the
Sync tab instead of closing them (`app.rs:508-510`). The mode is still open on return, so nothing
is lost, but this isn't what Android users expect.

**M5. A running game is only reported after the whole push flow.** The user picks the source and
targets, taps Next (a check runs), reads the confirm and taps Push, and only then gets "Refused:
The game is running; close it first" in Results. "Force close game" then stops the game but "the
refused action is not retried" (`dialogs.rs:402-420`), so the push dialog has to be done again.
The check at Next (`mod.rs:1042-1049`) could find a running game before the confirm.

**M6. Long-press menus are hard to discover on the Bank screen.** Renaming a tag, changing its icon
or deleting it, and duplicating or removing an item, are only reachable by long press or right-click
(`bank/mod.rs:152-176`). Unlike Swaps and Ground, the Bank screen shows no hint (phone-08). On
Ground, the hint "Hold or right-click a name for more" promises more, but the menu only holds
"Remove", the same as the visible button (`ground.rs:110`, `ground.rs:206`).

**M7. The New swap panel has problems.**
- It opens at the **top of the scrolled list** (`swaps.rs:257-261`) and is not scrolled into view.
  If the user had scrolled down, the add dialog closes and nothing seems to happen.
- "+ New swap" stays visible underneath (phone-07), and tapping it again reopens the name dialog.
- "Close" is the first control, beside the title (phone-07). It throws away the option order being
  built without asking (`swaps.rs:437-439`).

**M8. The add dialogs are one-way (phone-10, phone-12).**
- An item added by mistake can't be un-added from the dialog: a ✓ row does nothing
  (`bank/side.rs:150`, `ground.rs:167`).
- "Clear" only clears the search text (`add_dialog.rs:246-250`). Next to "Done" it reads like
  "clear what I added".
- Results stop at 50 without saying so (`ui/picker.rs:17`). The add dialog shows no count, and the
  picker's "{n} results" never goes above 50.
- Nothing says how many items have been added in this session (phone-10).

**M9. Some screen-reader names and keyboard focus are missing.**
- Repeated buttons don't name what they act on. There are 97 rows of "Remove" on Ground
  (`ground.rs:216`), and "Edit", "Delete line" and "Done" on every swap line (`swaps.rs:789-793`,
  `:853`). Sync does this right with `button_named`.
- A chip's state (left-click or deprioritised) is shown only by gold ink and a bar, or by a dashed
  border. Its accessible info carries only the text and an unrelated "selected" flag
  (`widgets.rs:220`). A screen-reader user can't tell which option is the left-click.
- None of the custom widgets (`any_button`, `chip`, `tick_row`, `segmented`, `collapsible`,
  `widgets.rs:382-676`) draw a **keyboard focus ring**. No code calls `has_focus`. On desktop, Tab
  moves focus invisibly, and in the danger dialog Cancel is focused "so Enter cancels"
  (`widgets.rs:854-860`) but nothing shows it.
- There is no Ctrl+S, Ctrl+Z or Ctrl+F on desktop.
- On the phone, a text field is drawn as an egui `Button` whose label is the hint or the text
  (`text_input.rs:556-567`), so it is announced as a button, not an edit field.

**M10. The unsaved state is described in file terms.** "1 unsaved" and "Unsaved: preferences2.dat"
(phone-01) name files. Users think in screens: preferences2.dat holds both Bank tags and Ground
items, and entryswaps and entryswapsalt are the two tabs of Swaps. "Bank & ground items: 3 changes"
would map better.

**M11. A bank error is shown far from its cause.** In "New tag", tapping an icon before typing a
name sets `self.error` (`bank/side.rs:126-128`). That error is drawn under the tag title in the
grid (`grid.rs:107-109`), not in the bottom panel where the user is typing. On a phone the panel
covers half the screen (phone-09), so the error may not be visible.

### Low

- **L1. Text doesn't scale with Android's font size**, and important text is small. Sizes are fixed
  (15 pt body, 12 pt small, `theme.rs:79-82`) and nothing reads the system font scale. Warnings use
  the 12 pt small style: "already has a … swap" in red or amber (`swaps.rs:409`, `:415`), the
  Pull/Push explanation and every hint (`widgets::muted`).
- **L2. Disabled buttons barely differ from enabled ones.** Disabled is muted ink on the BAR fill
  (4.5:1). Enabled plain is label ink on the background (8:1). Only the ink colour changes slightly,
  with the same border. Button and slot borders (BORDER on BG) are 1.5:1, below the 3:1 guideline
  for non-text contrast (`theme.rs:12-23`, `widgets.rs:393-403`).
- **L3. Text fields are 32 pt tall**, under the 44 touch minimum (`text_input.rs:567`, `:581`;
  phone-05 search box).
- **L4. Results never clear** (up to 12 runs, `mod.rs:40`). Every job also starts a follow-up
  "Reading accounts…" job (`mod.rs:1590-1593`), which keeps every button disabled for another root
  call.
- **L5. Empty-state wording differs between screens.** Swaps says "Open a folder on the Sync screen
  first." (`app.rs:601`), but the phone has no folders. Bank and Ground say "Open game files or a
  folder on the Sync screen." (`bank/mod.rs:32`, `ground.rs:24`). None has a "Go to Sync" button.
- **L6. On first run, menus and fonts are never built automatically.** They are only offered inside
  the "Item list, fonts and menus" section on Sync (`mod.rs:1679-1729`). The New swap panel then
  shows only "+ custom" and gives no reason or link to "Refresh menus" (`menus.rs:139` appears only
  on Sync).
- **L7. A tap on the backdrop closes a modal** (`widgets.rs:877-878`). For the push dialog, that
  silently drops the chosen source and targets.
- **L8. Back is ignored while a job runs**, with no feedback (`app.rs:477`).
- **L9. Herb labels tell clean from grimy by colour only** (white K vs green K, phone-08,
  `theme::GRIMY`). The sprites differ and RuneLite does the same, so this is acceptable.

---

## 3. Proposals

### P1. A session bar: account, changes, Save and job status on every screen  (Effort: M)

Replace the "1 unsaved" label with a slim bar under the screen tabs, shown on every screen.

```
+--------------------------------------------------------------+
| Sync | Swaps | Bank | Ground items                           |
+--------------------------------------------------------------+
| ● Test Main · u0 copy      3 changes      [Undo]   [ Save ]  |   <- session bar
+--------------------------------------------------------------+
|                                                              |
|   ...screen...                                               |
|                                                              |
+--------------------------------------------------------------+
| ⟳ Pulling… (grant the root prompt if asked)                  |   <- job strip, only while busy
+--------------------------------------------------------------+
```
Once a job finishes, the job strip turns into a toast for about 4 s, "✓ Saved 1 file · Details",
or for a failure, a red toast that stays until dismissed: "✗ Push refused: game running ·
[Force close] [Retry]". "Details" opens Results.

- Account: the open source in gold, so the user always knows whose files are being edited (H3).
  Tapping it goes to Sync.
- "3 changes" counts edits (the session has `revision()`, `mod.rs:416`), not files (H2, M10).
  Tapping it lists the changes per area (Bank / Ground / Swaps).
- Save works from any screen. Drop the confirm for a copy in `current/`, keep it for a game-folder
  save, and disable Save when nothing has changed (M2).
- The job strip lives in a `Panel::bottom` drawn above the action bars, whatever is scrolled (H4).
  Errors from `self.error` go to a toast instead of the top of the Sync scroll area.

Trade-offs: one more row of vertical space on a phone (about 36 dp), which could be merged into the
tab row in landscape. Results stay as the full log, and toasts are only summaries. This fits the
existing architecture: `SyncScreen` already owns `job`, `log` and `error`, and the bar only reads
them. Mostly a move of `editing_section`'s Save/Discard plus a small toast widget.

### P2. Undo instead of confirms for in-session edits  (Effort: M)

All edits change in-memory copies of three small files (swap files and `Prefs`). Keep a stack of
up to about 50 snapshots of the changed file before each edit (`apply_edit` in `swaps.rs:163` and
`commit` in `bank/mod.rs:298` and `ground.rs:176` are the only three write points). Then:

```
 phone, after tapping Remove on "Bucket":

 |  Spade                         [ Remove ] |
 |  Logs                          [ Remove ] |
 +-------------------------------------------+
 |  Removed "Bucket"                  UNDO   |   <- 5 s snackbar above the action bar
 +-------------------------------------------+
 |              + Hide items                 |
```
- Delete line, removing an item, removing a hidden name, removing the last option, a chip tap and
  a drag-move all become instantly undoable (H2, H1 mitigation).
- **Drop** the bank "Delete tag" confirm and the "Remove account" confirm (Remove is already
  reversible). **Keep** confirms only for actions that write to disk or the game: Push, Pull over
  conflicts, Restore, Delete, game-folder Save. Restyle Discard as a danger dialog with Cancel
  focused (M2).
- Desktop: Ctrl+Z and Ctrl+Shift+Z, plus an "Undo" button in the session bar (P1).
- Discard leaves this stack alone. Discard itself could be undone for the session by keeping the
  discarded state until the next edit.

Trade-offs: memory is trivial (files are KB-sized). The undo stack must be cleared on open, save,
reload and `adopt_saved` (the same places the views reset today, `app.rs:331-335`). The snackbar
needs a small shared widget. Undo across screens (an edit made on Bank, undone from the Swaps
screen) should work because the stack is per session, not per view.

### P3. Touch-safe gestures and Back-aware modes  (Effort: S to M)

1. **Scrolling wins on touch.** On touch, start a drag of a bank item, a tag or a chip only after a
   short hold (about 250 ms) without moving. A quick flick scrolls. Mouse drags stay immediate. In
   the swaps view, consider making tap open edit mode rather than deprioritise, or keep tap and rely
   on P2's undo:
   ```
   finger down on item ──moves > slop before 250 ms──> scroll the list
                        └─held 250 ms, still──> lift item (haptic tick), drag to place
                        └─held 500 ms, still──> Choose Option menu (as today)
   ```
   This is the same pattern as Android launchers and the OSRS mobile bank. `widgets::held_still`
   (`widgets.rs:954`) already does the hold timing.
2. **Back closes the innermost mode first**: edit mode, then New swap, then the bank side panel,
   then rename, then tab, then background. Each view exposes `fn back(&mut self) -> bool`, and
   `back_fallback` asks the current view before switching tabs (`app.rs:502`) (M4).
3. **Account rows get a menu for the rarely used actions** (M3):
   ```
   Test Main · u0
   [ Game folder ] [ Copy in current/ ]  [ ⋯ ]
                                           ├ Backups…
                                           ├ Remove from app…
                                           └ Delete permanently…   (red)
   ```
   Daily actions stay visible, the four red buttons go, and each account row is about half as tall
   on a phone. Delete keeps its tick-box dialog.

Trade-offs: a hold before dragging slows deliberate reordering slightly. Edit mode's drag handles
can stay immediate, since a handle is an explicit target. The overflow menu hides Delete one level
deeper, which is the point, but it must still be announced by name ("More actions for Test Main ·
u0").

---

### Quick wins (S each)
- Disable the confirm's Save when the lines say "Can't save" (`mod.rs:1351`). Disable Save when
  nothing has changed.
- Show `self.error` next to the button that caused it, or in P1's toast (H4).
- Push confirm: one summary line per account ("Test Alt · u10 ← Test Main copy (3 files)"), with
  conflicts first and the per-file list folded away (M1).
- Name repeated buttons: "Remove Bucket", "Edit Battlestaff", "Delete line Battlestaff".
- Add the chip state to its accessible name: "Deposit-All, left-click".
- Draw a 2 px gold focus ring on every custom widget when `resp.has_focus()`.
- Bank hint under the tag title: "Tap an item for its bank swaps; hold or right-click a tag or item
  for more."
- Scroll the New swap panel into view when it opens, and hide "+ New swap" while the panel is open.
