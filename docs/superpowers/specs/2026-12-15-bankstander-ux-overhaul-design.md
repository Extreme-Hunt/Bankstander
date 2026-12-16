# bankstander: UX overhaul (design)

**Date:** 2026-12-15 · **Status:** draft for the user's approval; a builder check's questions are answered in step 2 · Builds on the editor design
(`2026-12-02-bankstander-design.md`), the theme design (`…-theme-design.md`) and the accounts
design (`2026-12-03-bankstander-accounts-design.md`). Where this document disagrees with them, it
wins.

## Why

A UI/UX review with four reviewers looked at every screen at phone, phone-landscape, laptop and
desktop sizes. Each reviewer had their own lens: structure and flows, visual design, mobile vs
desktop, and interaction and safety. Their reports are in
`references/2026-12-15-ux-review/` (`1-structure-flows.md` … `4-interaction-safety.md`; the brief
is `0-brief.md`). The eight problems that mattered most:

1. The editor screens never say which account is being edited.
2. Save exists only on the Sync screen. Getting one changed swap into the game takes about
   11 actions.
3. Accidental one-tap edits, and no undo other than Discard (which drops everything).
4. The Sync screen is a catch-all. Four red "Delete…" buttons dominate it, and progress and
   errors show where the user isn't looking.
5. Desktop is a stretched phone layout.
6. With the RuneScape fonts installed, nearly all text is pixel text, data included.
7. The hierarchy is flat or inverted: tab styles, button weights, contrast, overloaded gold.
8. Swap lines have no context: five lines all read "Battlestaff".

The user agreed with every recommendation on 2026-12-15. They also decided:

- **Live-first editing.** "Live-first editing could be possible if we make backups before we
  save." Pulling into `current/`, editing there and pushing is now obsolete ("if we do
  live-first editing this workflow will be obsolete"). Settings are never copied between
  the PC and the phone.
- **Hold-to-drag everywhere you can scroll.** "My phone has no scrollbar in the bank, so it's
  hard to tell, but I think it would be handy everywhere there's scrolling nonetheless."
- **Layout:** adaptive (one app, three size classes), not a ground-up redesign.
- **Look:** refined RuneScape, with pixel fonts for game words and chrome and a readable font
  for data.

## Goals

- **Always clear what is being edited.** The account and its save state are visible on every
  screen.
- **Edit to game in a few taps.** Open (automatic), edit, Save: the edit is in the game, backed
  up.
- **Mistakes cost nothing.** Edits are undoable. Scrolling never moves things. Saves can be
  restored in one tap.
- **The main screen shows what matters.** Accounts first, and the rare and dangerous actions
  one level down.
- **Desktop uses its width.** Desktop gets list+editor and grid+inspector panes. The phone keeps
  its thumb-first layout.
- **The game look stays, legibility improves.** The game look stays, and data is readable.

## Non-goals

- Copying settings between the PC client and the phone.
- A separate desktop shell. Multi-account compare and bulk editing, as tables.
- Multi-select in the bank grid (possible later).
- Changing the file formats, the backup layout or retention.

## Anti-goals

- **Unbacked writes.** Writing a game file without a backup first.
- **Writing during play.** Writing while the game runs. Today's refusal, and its "Force close"
  offer, stay.
- **Silent edits.** An edit that happens without the user meaning it (a flick, a stray tap) and
  can't be undone.
- **Hidden identity.** Losing track of which account is open, which is already an anti-goal of
  the accounts design.
- **A worse phone.** Making the phone worse to make the desktop better.

## Approaches considered

- **A. One step at a time in the existing code (chosen).** Five steps. Each gets its own plan,
  implementation, review and APK. The user can try each one before the next starts. A wrong turn
  costs one step.
- **B. Everything on one long branch.** There are fewer half-way states, but weeks pass without
  a usable APK, and the review at the end is very large.
- **C. Visual pass first.** The change is visible quickly, but step 2 moves most of the widgets
  that the visual pass would restyle, so that work would be done twice.

The order came from the review's roadmap, with live-first moved up. The session bar, the
Accounts home and live editing depend on each other, so they are one step:

| Step | What | Effort |
|---|---|---|
| 1 | Quick wins | S |
| 2 | Live-first: Accounts home, Settings, session bar, swap context labels | M–L |
| 3 | Undo, and hold-to-drag everywhere you can scroll | M |
| 4 | Visual pass: refined RuneScape | S–M |
| 5 | Adaptive layout: desktop panes, phone bottom navigation | M |

Each step ends with an APK for the user. It also ends with screenshots at the four review sizes,
before and after, rendered by the existing wgpu harness (`app_layout_tests.rs`). The screenshots
are not committed, because they contain game art.

---

## Step 1: quick wins

These are small fixes that stand on their own and don't depend on the later structure.

- **Save.**
  - Save is disabled when nothing has changed. Today `primary_if(ui, idle, "Save")` ignores the
    dirty state (`ui/sync/mod.rs:1804`).
  - When a confirm says "Can't save: …", its Save button is disabled.
    `confirm_choice` always passes `can_confirm = true` (`ui/sync/mod.rs:1351`,
    `widgets.rs:719-733`).
- **Discard.** Discard (and "Discard and open") uses the danger dialog, with Cancel focused,
  not the gold primary button. Bank "Delete tag" does the same.
- **Desktop keys.**
  - Ctrl+S saves (through the same path as the Save button, confirm included).
  - Ctrl+F focuses the current screen's search.
  - Ctrl+1…4 switches screens.
  - Escape closes the innermost open mode (the same as Android Back, see step 3).
- **Errors beside their cause.**
  - A Sync error caused by a button low on the screen (for example "No accounts were found to
    push to", `ui/sync/mod.rs:1028`) is shown next to that button. It also scrolls into view.
  - The bank "New tag" error is shown in the panel where the user is typing
    (`bank/side.rs:126`, `grid.rs:107`).
- **Named repeated buttons.** Repeated buttons get accessible names that include their target:
  "Remove Bucket", "Edit Battlestaff", "Delete line Battlestaff" (`ground.rs:216`,
  `swaps.rs:789,853`).
- **Chip names.** A chip's accessible name says its state: "Deposit-All, left-click",
  "Trade, moved to the bottom".
- **Keyboard focus.** A visible focus ring (2 px gold) is drawn on every custom widget that has
  keyboard focus (`any_button`, `chip`, `tick_row`, `segmented`, `collapsible`; `widgets.rs`).
- **Touch targets.**
  - `TOUCH` goes from 44 to 48 dp on Android (`theme.rs:72`).
  - Text fields are at least the touch height (`text_input.rs:567,581`).
- **Hints.** The Bank screen gets a hint line: "Tap an item for its bank swaps; hold or
  right-click a tag or item for more." Ground's hint drops the promise of "more", since its menu
  only has Remove.
- **New swap panel.** When it opens, it scrolls into view, and "+ New swap" is hidden while it
  is open (`swaps.rs:257-261`).
- **Add dialogs.** In the add dialogs, "Clear" becomes "Clear search". The list says when it
  stops at 50 results.

Out of step 1, because step 2 replaces them: moving Pull/Push, changes to the account rows,
and the "1 unsaved" label.

---

## Step 2: live-first

### The model

- **Edit live.** An account's **game files** are what the user edits. "Copy in `current/`" stops
  being something the user opens.
- **Save.** Save writes to the game through today's `SaveTarget::Game` path (`osrs-sync`
  `ops.rs` `save_files`). That path refuses while the game runs (`ensure_closed`), backs up the
  game files and their `current/` copy, then writes both. **The save code doesn't change.**
- **Copies stay.** `current/<where>-<id>/` copies are still written by every save and copy
  operation, as hidden snapshots next to the backups. They are no longer shown or opened. (The
  builder's call: removing them would mean changing `osrs-sync` and its tests for no visible
  gain.)
- **Pull and Push go.** "Pull" and "Push…" leave the interface.
  - **Push.** Push is replaced by "Copy settings to accounts…".
  - **Pull.** Pull is no longer needed: every save keeps the copy in step, and Copy refreshes
    its source first.

### Start-up

- **Reopen the last account.** The app reopens the account the user edited last (stored by
  `AccountId`, in the app's own storage beside the drafts). This happens after the draft
  question, as today.
- **Fallback.** If that account is gone or unreadable, nothing is opened. The Accounts home
  says why, in one line.
- **Desktop folder.** Desktop's start folder argument (`start_dir`) still wins.

### Screens and navigation

The screens become **Accounts · Swaps · Bank · Ground items**, plus **Settings**, reached
through a gear in the screen bar (the bottom navigation in step 5). Android Back still goes to
the first screen, now Accounts.

**Accounts** (replaces Sync):

```
[session bar]
Accounts                                     (phone: u0 "Personal", u10 "Work"; PC: "PC")
┌ Test Main          Personal      editing  ⋯ ┐  <- the open one is marked
│ Last saved 21:40 · backed up                │
└─────────────────────────────────────────────┘
┌ Wwwwwwwwwwww Wwwwwwww 6789   Personal     ⋯ ┐  <- tap a card to edit it
└─────────────────────────────────────────────┘
┌ Test Alt           Work                   ⋯ ┐
└─────────────────────────────────────────────┘
⋯ = Copy settings to accounts… · Backups… · Remove from list… · Delete…
```

- **Opening an account.** Tapping a card opens that account live. With unsaved edits on
  another account, the existing "save or discard first" choice is asked first.
- **Card contents.** A card shows the account name (in the readable font, see step 4), its
  place in plain words, and "editing" for the open one. When relevant it also shows a status
  line: "Game running: close it to save", "Files unreadable", "Missing alt swaps file".
- **The ⋯ menu.** The ⋯ menu uses the existing Choose Option menu. Its rare actions are
  "Delete…" (red text inside the menu, keeping its tick-box dialog), "Remove from list…" and
  "Backups…". The four red buttons go.
- **Labels.** u0 → "Personal", u10 → "Work", Pc → "PC", in labels. The ids stay in accessible
  names and in the Results log.
- **Removed accounts.** "Removed accounts (n)" stays at the bottom of Accounts, folded.

**Copy settings to accounts…** (replaces Push):

- **The dialog.** It opens from a card's ⋯. The source is that account. The targets are the
  other accounts on this device, ticked by the user, with none ticked by default.
- **What gets copied.** It shows what is copied: "Swaps, alt swaps, bank tags and ground items
  (all three files)". Copying stays whole-file, as before.
- **The confirm.** It says, once, "Test Main → Test Alt, Wwww…6789". The conflict warnings
  ("… changed in the game since …") come first. The per-file list is folded.
- **Unsaved edits.** If the source has unsaved edits, the confirm offers "Save and copy", as
  "Save and push" does today.
- **How it runs.** The job refreshes the source's copy from its game files (today's pull for
  one account), then pushes that copy to the targets (today's push). Both steps keep their
  backups and their game-running refusal.
- **Game running.** The game-running check runs **before** the confirm (`ui/sync/mod.rs:1042`).
  This avoids a refusal after the whole flow (review 4, M5).

**Backups…:**

- **The list.** The account's backup times, as today.
- **Restoring.** Tapping a time leads to a confirm, "Restore Test Main's files from 21:40 to the
  game?", with the files listed. Restore puts the backup into the game. It first backs up the
  current game files, so a restore is itself restorable. It refuses while the game runs.
- **How it runs.** The job is today's restore to the copy, followed by today's push of that copy
  to the same account.
- **The open account.** If the account is open with unsaved edits, Restore asks to save or
  discard first. Afterwards the open session reloads.

**Settings** (everything app-level, moved out of Sync):

- **Contents.** Item list (status and refresh), Fonts, Menus, Display (herb labels), Keep backups
  (retention), Results log, Licences and build.
- **Desktop.** Desktop adds "Open folder…" (advanced: edit any folder holding the three files)
  and the bankstander folder choice, in plain words: "Backups folder".
- **Game files list.** The "Game files" list with byte sizes goes. Its useful signals (missing,
  unreadable, last saved) move onto the account cards.

### Session bar (on every screen)

```
phone:    [Test Main · Personal ▾]        • 3 changes   [Save]
desktop:  [Test Main · Personal ▾]  • 3 changes   (Undo, step 3)   [Save  Ctrl+S]
```

- **Account chip.** It shows the open account. Tapping it goes to Accounts. With nothing open
  it reads "No account open". In that case the editor screens show one line and a "Choose
  account" button, which replaces today's three different empty-state messages.
- **Change count.** It counts **edits**, not files. Each `apply_edit` / `commit` counts one, and
  the count resets on save, discard and load. Tapping it lists the changes per area
  ("Bank tags: 2 · Ground items: 1 · Swaps: 0").
- **Save.**
  - Save is disabled at 0 changes.
  - Saving asks **no confirm**: the backup is the safety net. While it runs, the job strip shows
    "Saving…".
  - On success, a toast reads "Saved to the game · backup 21:40", with **Restore** (one tap opens
    that backup's restore confirm).
  - A refusal (game running) is a toast that stays: "Not saved: the game is running ·
    [Force close] [Retry]".
- **Discard.** Discard moves into the change-count sheet, as a danger action.
- **Job strip.** A one-line `Panel::bottom` above each screen's action bar while a job runs, for
  example "Copying settings… (grant the root prompt if asked)". It replaces the spinner at the top
  of the Sync scroll area.
- **Toasts.** Results become toasts: success fades after about 4 s, and failure stays until
  dismissed. "Details" opens the Results log in Settings.

### Swap lines

- **Context label.** Each line gets a context label from its `Category`: "Bank · Withdraw",
  "Bank · Deposit", "Shop · Buy", "Shop · Sell", "Worn", "NPC/object", "Item".
- **One vocabulary.** The filter chips and the New swap tabs use the same words:
  Item · Worn · Withdraw · Deposit · Buy · Sell · NPC/object. Buy and Sell split today's "Shop"
  filter, and "Worn" joins the filter.
- **Edit.** Edit becomes a trailing ✎ on the name row, which halves each line's height.
- **Help line.** "Deprioritise" becomes "Move to bottom" in the help line and accessible names.
  The behaviour is unchanged.

### Wording

| Today | Becomes |
|---|---|
| Sync (screen) | Accounts |
| Game folder / Copy in current/ (buttons) | tap the account card |
| Push… | Copy settings to accounts… |
| Remove… | Remove from list… |
| u0 / u10 / PC | Personal / Work / PC |
| 1 unsaved | • 3 changes |
| Unsaved: preferences2.dat | (change sheet) Bank tags: 2 · Ground items: 1 |
| Open a folder on the Sync screen first. | No account open · [Choose account] |
| Alt swaps | Shift-click swaps |

### Desktop in step 2

- **Accounts.** Desktop lists the PC client's accounts (`Place::Pc`) the same way. Saving into a
  PC account folder already refuses while the client runs. The client writes on exit.
- **No PC client.** If no PC client is found, Accounts says so and points to "Open folder…" in
  Settings.

### Drafts

Drafts work as today: one per source (`drafts::file_name_of`), kept on pause and offered at
start, with the existing note when the files changed since the draft was written. A draft names
its account, not "copy" or "game folder". If the draft's account no longer exists, the draft is
offered for discard only. If the user restores a draft, its account is the one opened, not the
last-opened account.

### Game files that change while an account is open

Live editing means the game can write an account's files while the app has them open: the
phone app stays open while the user plays. The builder's calls (review question 1):

- **Quiet reload.** When the app comes back to the foreground, or Save's running-game check
  passes, the open account's files are read again and hashed. A file that changed on disk and has
  **no unsaved edits** in the app is reloaded without asking, and a toast says so ("Reloaded
  bank tags: the game changed them").
- **Conflict.** A file that changed on disk **and** has unsaved edits stops Save with the one
  dialog Save can show: "The game changed preferences2.dat since you opened it." The choices
  are **Keep my edits** (save over it, after the usual backup), **Use the game's**
  (drop the edits to that file and reload it), and Cancel. Other files save normally.
- **Where it lives.** The check compares against the session's `original` bytes, in the editor
  crate. `save_files` doesn't change.

### When Copy settings or Restore touches the open account

- **Unsaved edits.** If the open account is a target (Copy) or the account being restored and
  has unsaved edits, the user is asked to save or discard first, as for opening another account.
- **Afterwards.** Once the job finishes, the open session reloads from the game files. Its change
  count, undo stack and draft are cleared, as after any load.

### Save refusals without a confirm

- **Known in advance.** Save is disabled, with the reason as a tooltip and in the change sheet,
  for anything the session already knows: an encoding error, an unreadable or unknown file,
  no PC client. This replaces today's "Can't save: …" confirm text (step 1 disables that
  confirm's button first).
- **Found while saving.** The game is running, or a write fails: a toast that stays, as described
  under the session bar.

### Restore points

- **Which backup.** The Save toast's Restore and Backups… restore the **game files' backup
  round** of that save (round 1, the `_N`-less names), not the copy's round. The job writes those
  bytes to the game (backing up the current game files first) and brings the `current/` copy in
  line. It doesn't go through the copy, so a copy that has drifted can't be restored by mistake.
- **Pruned.** If retention has pruned that backup, Restore says so instead of offering a time
  that's gone.

### The change count and undo (step 3 preparation)

- **What it counts.** The count is a counter of edits per file kind. Step 3's undo decrements
  it, and redo increments it. A file whose bytes equal its baseline again counts 0 (the existing
  `baseline` comparison), so undoing everything disables Save.
- **One file per edit.** Each edit writes one file (the three write points each own one file
  kind), so an undo snapshot is always one file.

### Root on Android

Root access asks once and remembers the answer (`Fs::root_ok`). Start-up reopens the last
account only after that check. If root is denied or can't see the game's files, nothing is
opened and the Accounts screen shows today's root note with "Check again".

---

## Step 3: undo and hold-to-drag

- **Undo.**
  - **The stack.** One stack per session: up to 50 snapshots of the file an edit changes,
    taken in the three write points (`swaps.rs` `apply_edit`, `bank/mod.rs` `commit`,
    `ground.rs` `commit`). It is cleared on open, save, discard and reload.
  - **The snackbar.** After an edit that removes or reorders (Delete line, Remove item, Remove
    hidden name, chip move, drag move), a 5 s snackbar appears above the action bar:
    `Removed "Bucket" · UNDO`.
  - **Where undo lives.** The session bar gets an Undo button (desktop: Ctrl+Z, and Ctrl+Shift+Z
    to redo). It works across screens.
- **Confirms that go.** Delete tag, and Remove from list (which can be reversed).
- **Confirms that stay.** Copy settings, Restore and Delete, plus the Discard danger dialog.
- **Hold-to-drag.**
  - **Everywhere you can scroll.** On touch, a drag starts only after a 250 ms hold without
    moving, everywhere inside a scroll area: bank items and tags, swap chips, edit-mode option
    rows (handles included) and any other draggable. A move beyond the touch slop before
    250 ms scrolls instead.
  - **Hold timings.** Holding 500 ms still opens the Choose Option menu, as today.
    `widgets::held_still` already does the timing.
  - **Mouse.** Mouse drags start immediately.
- **Tap no longer edits in browse mode.** In the swaps list, a chip tap opens that line's editor
  instead of deprioritising (review 1, H6): on the phone today's in-list edit mode, from step 5 the
  full-screen page (Compact) or the editor pane (Medium and Expanded). Moving an option happens in
  the editor.
- **Back and Escape close the innermost mode first:** the editor or New swap panel, then the bank
  panel or tag rename, then the screen. Each view exposes `fn back(&mut self) -> bool`.
  `back_fallback` (`app.rs:502`) asks it first.
- **Tap on the backdrop.** It no longer closes a dialog that holds choices (Copy settings).

---

## Step 4: visual pass (refined RuneScape)

Tokens and type roles come from review 2, proposal A (`2-visual-design.md`):

- **Type roles.**
  - **Pixel faces** for chrome and game words: screen and section titles, buttons, tabs, swap
    option names, tag names, the Choose Option menu, and item overlays.
  - **A readable sans** for data and prose: account names, numbers, dates, paths, hints, dialog
    bodies, checkbox and radio labels.
  - **Section titles** are sentence case, without letter-spacing.
- **Colours.**
  - **Primary button:** PRIMARY_FILL `#5a3d1c` with a gold edge.
  - **Control edges:** `#7a6a52` (≥ 3:1). BORDER stays for passive frames.
  - **Disabled:** a transparent fill, a 50 % edge and `#6a5e4e` ink, with no shadow.
  - **Unsaved:** one treatment, the WARNING amber pill. Gold is kept for selection.
- **Spacing.** A 4-pt scale (4/8/12/16/24/32) as named tokens. Static text rows are no longer
  padded to the touch height.
- **Three tab levels.**
  - **Screens:** boxed, pixel.
  - **Sub-tabs:** underline, pixel.
  - **Filters:** small pills, sans, no gold edge.
- **Bank grid.**
  - **Empty slots:** a faint dot. Filled items are unboxed, as in the game. A box shows only on
    hover or as a drop target.
  - **Sprites:** 2× when a cell is ≥ 72 px.
  - **Fallback:** one fallback everywhere: the item's first letters, with the id in the tooltip.
- **Shadows.** The text shadow is kept only on imagery (grid overlays).
- **Herb labels.** RS Small face with a shadow, bottom-left.

---

## Step 5: adaptive layout

- **Size classes.** Three shared classes, computed once in `App::layout` and passed down:
  Compact < 600, Medium 600–1023, Expanded ≥ 1024 (in points). There is also a `short` flag at
  height < 480. They replace the per-screen `720` / `480` checks.
- **Compact (phone portrait).** The bottom navigation bar replaces the top tabs. The editor
  opens as a full-screen page with ←. The bank panel stays at the bottom.
- **Medium.** Today's wide bank layout. Swaps is list-only, with the editor as a right pane
  from 840 pt. When `short`, the action button moves into the top bar.
- **Expanded (desktop).**
  - **Swaps:** a resizable list pane (one dense row per line) with the editor or New swap form
    in the central pane. ↑/↓ moves the selection, Enter edits, Del deletes.
  - **Bank:** tags | grid | a persistent inspector. The inspector has tabs: Add items, embedded
    instead of a modal, with drag from the list into the grid; and Bank swaps. Cells have hover
    tooltips with the item name.
  - **Accounts:** two columns, accounts and the open account's details.
  - **Ground:** the name and Remove side by side, 2–3 columns.
  - **Width cap.** Content is capped at a readable width where it doesn't fill panes.
  - **Window size.** The window has a minimum size.
- **Rollout.** The order is Bank, then Swaps, then Accounts and Ground, then the phone's bottom
  navigation.

---

## Testing

- **Behaviour tests.** Every step keeps the existing egui_kittest tests green and adds its own,
  in the style of `app_*_tests.rs`: role and label queries, phone sizes from
  `app_layout_tests.rs`, and the overflow checks.
- **Step 2.**
  - **Start-up:** reopens the last account; nothing is opened when the account is gone.
  - **Save:** Save from every screen reaches `SaveTarget::Game`, and is disabled at 0 changes.
  - **Copy settings:** runs pull-then-push, with no targets ticked by default and the
    running-game check before the confirm.
  - **Restore:** restores to the game with a backup first.
  - **Wording:** no "current/" in any visible label.
- **Step 3.**
  - **Undo:** undo per write point, the stack cleared on save.
  - **Gestures:** a flick that starts on a bank item scrolls and doesn't move it, using
    simulated touch events; a 250 ms hold drags.
  - **Back:** Back closes modes in order.
- **Device.** The user checks each APK on the phone. On desktop, UI checks stay inside the
  kittest harness, never with OS-level input.

## Left to the builder

- **Storage keys.** The exact storage key and format for "last opened account".
- **Toasts and job strip.** The toast and job-strip widgets, and their placement against the
  safe-area insets.
- **Copy and restore jobs.** How Copy settings and Restore chain the existing jobs: one job with
  two phases, or two jobs back to back, as long as a failure in the first phase stops the second
  and is reported once.
- **Move the code.** How the sections in `ui/sync/mod.rs` move into `ui/accounts` and
  `ui/settings`. Moving the existing functions is preferred to rewriting them.
- **Font.** Whether the readable font is the bundled Ubuntu (today's fallback) or another
  licence-compatible sans. If a new one is bundled, the licence goes into the notices.
  *Decided 2026-12-16:* Noto Sans is bundled in place of Ubuntu, and a "Font" setting
  picks RuneScape or Noto Sans for every text.
