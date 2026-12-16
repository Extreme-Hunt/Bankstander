# bankstander: one entry per Jagex account (design)

**Date:** 2026-12-03 · **Status:** approved by the user 2026-12-03 ("Yes") · Supersedes the profile labels in
the theme spec's Addendum 5 (that note, "settings apply to every account on the profile", was
wrong).

## Why

The user logged in with a second Jagex account on u0 and found no swaps, no bank tags and no
hidden ground items. After logging back in with the main account, everything was back. The
game keeps all three files per account, in
`…/Old School Runescape/users/<account id>/`. The app opens one account folder per
profile, so every other account is invisible to the app. The user chose approach **A**: find
every account and let the user choose what to edit and where to copy.

## Approaches considered

- **A. Discover all accounts (chosen).** List every `users/<id>/` folder on u0, u10 and PC.
  The editor opens any of them, and Push copies one account's files to the accounts the user
  ticks.
- **B. One configurable account per profile.** This is a smaller change, but it still allows
  only one account per profile, and two accounts on the same profile can't be edited side by
  side.

## Goals

- **Show every account.** Every account folder found on the phone's profiles (u0, u10) and on
  the PC client is listed and can be edited.
- **Copy freely.** Copy from any account to any set of accounts, including making them all the
  same.
- **Readable names.** Each account is shown by name, not by its id.

## Non-goals

- Creating an account folder that the game hasn't made. The user has to log in with that
  account at least once on that profile.
- Merging two accounts' swaps or tags. Copying stays whole-file, as today.

## Anti-goals

- Writing into a folder the game doesn't use.
- Overwriting an account's files without a backup.
- Mixing up which `current/` copy belongs to which account.

## Design

- **Account.** An account is `(where, id)`, where `where` is u0, u10 or PC. It's found by
  listing the `users/` root on each side.
  - **Which folders count.** A folder counts if it has at least one of `entryswaps.dat`,
    `entryswapsalt.dat` or `preferences2.dat`.
  - **Fs support.** `Fs` gains `list_dir`. RootFs runs it through `su`, as the other root
    commands do, and it is tested with MemFs.
- **Name.**
  - **Source.** The name comes from that folder's `preferences2.dat` string at key `0x0234`.
    It is probably the character or display name. This is **unverified**, and the first pull after this change
    shows it.
  - **Fallbacks.** If there is no name, the app shows `…` followed by the last 4 digits of the
    id.
  - **Duplicate names.** If two different ids have the same name, the last 4 digits are added
    to both.
  - **Same account, different place.** The same id on u0 and PC is the same account and gets
    the same name, labelled by where it is: "Test Main · u0" and "Test Main · PC".
- **Working copies.**
  - **Layout.** Every account, including all PC accounts, gets its own folders:
    `current/<where>-<id>/<file name>` and `osrs_backups/<where>-<id>/`.
  - **Missing files.** When a found account lacks one of the three files (for example, an alt
    that never saved swaps), the file is reported as a neutral "skipped" line, not a failure.
- **Pull.** Pull copies every discovered account to its own `current/` folder. Results lines
  read "Test Main · u0: entryswaps.dat -> current/".
- **Push.**
  - **Choosing.** The user picks a source, one account's working copies, and ticks the target
    accounts.
  - **Presets.** Two presets are offered: "each to itself", which is today's "Push each", and
    "this account to all".
  - **Confirming.** The confirm dialog lists every target account and file.
  - **Safety.** The rule "refused while the game runs" is unchanged. Targets are only
    discovered folders, so the app never creates `users/<id>`.
  - **PC (Windows).** The same push dialog is used on the PC. The PC's users root is discovered
    the same way, replacing the single PC account folder.
- **Editor.** "Open for editing" lists every account's game folder and its `current/` copy.
  The status table and the game-running guard work per account.
- **Experimental flags and the tag features** are per file and don't change.

## Left to the builder

- The exact widget for picking targets. It must be a checkbox list using `ui::widgets` and
  must fit 360 px.
- How the name is read cheaply. Parsing `preferences2` is fine, because the files are small.

## Verification

- **Tests.** Unit tests use MemFs with three accounts: two on u0 and one on u10, plus PC with
  the same id as u0. They cover:
  - discovery
  - naming and its fallbacks
  - each account mapping to its own folders
  - pull and push to the ticked targets
  - refusing a target that isn't a discovered folder
- **Layout test.** The layout test is extended with 4 accounts and long names.
- **On the phone (user).**
  1. Pull. Both u0 accounts show with their names.
  2. Edit the alt account's swaps, then push to the alt only.
  3. Log in as the alt and check that the change is there and that the main account is
     unchanged.

## Addendum (2026-12-03): keep each account's own name on push

**Verified by the user on the phone:** `preferences2.dat` key `0x0234` is the Jagex account name.

The user noted two things about pushing one account's `preferences2.dat` to another:
- **The game doesn't care.** The game rewrites the name at the next login, and the old tool always did this.
- **The editor's labels would be wrong.** The editor reads that name for its labels, so after the push the target would be labelled with the source's name.

**Rule:**
- **Pushing to another account:** when `preferences2.dat` is pushed from one account to a different account, the bytes written keep the **target's** own key-`0x0234` value. The raw cp1252 bytes are copied unchanged, including the non-breaking space. Every other byte is the source's.
- **When the target has no name to keep:** if the target has no `preferences2.dat` (the file is created) or no name in it, the value is written as an empty string. The label then shows "… 1234" until that account logs in.
- **Each to itself:** "Each to itself" and same-account pushes don't change the name.
- **No parse:** if the source file can't be parsed, the push of that file fails for that target, with a report line. It is never written half-changed.
- **Confirm screen:** the note "may show as <name> until they next log in" is removed.

## Addendum (2026-12-03): delete an account folder

**User decisions (2026-12-03):**
- **Delete:** "Really delete it". The user can delete a game account folder for good. The alternatives they were shown and declined: hide the account in the app, or move its files to `osrs_backups/` as a reset.

### Delete an account folder

> **Revised 2026-12-07 (Task 12r): "Delete…" covers both the game folder and the copy.** The user: "I was able to delete the data, however I've noticed when pulling it would also try to pull data from the deleted game folder, as well as pushing to it until I closed and reopened the app after a game folder delete. It also shows still the button for the copy in current for other alt, which I think the delete button should cover, it should cover both." What follows is the rule as revised; the original keep-the-copy rule is superseded.

**Where:** the Sync screen. Every account row gets "Delete…", including an account that only has a copy left in `current/` (Test Alt · u0 in the user's screenshot). It is styled as a destructive action and kept apart from Open, so it can't be tapped by mistake. Its accessible name is "Delete <display name>".

**Confirm (my call on the shape):** a dialog titled "Delete <display name>'s game folder and copy?" ("…'s game folder?" or "…'s copy?" when only one exists). It shows:
- the full path of each folder that will be deleted, each with its files
- the warning "This can't be undone. The game makes a new folder with default settings the next time this account logs in here." (just "This can't be undone." when the game folder is not part of it)
- for a copy-only account of the other side (a PC account's copy on the phone, a u0/u10 copy on the desktop): "Only the copy in current/ is deleted; the game folder on the <PC|phone> is not touched."
- the note "The backups in osrs_backups/ are kept, so you can restore from them."

The red "Delete for good" button is enabled only after the user ticks "I understand this can't be undone". "Cancel" is the default.

**Which folders:** the dialog finds them afresh when "Delete…" is pressed (a fresh `discover()` and a check of `current/<key>/`), not from the possibly out-of-date account list. If neither is there, no dialog opens and Results says "<display name>: nothing to delete".

**What it does:** it removes exactly the folders the dialog showed (`users/<id>/`, `current/<key>/`, or both) and everything in them. A folder that appeared since is left alone; a shown folder that is gone by then is skipped and reported as not found.
- **How it runs:** on the phone each runs through su as `rm -rf -- '<path>'`, quoted with `sh_quote`. On the PC it uses `remove_dir_all`. The game folder goes first; if that fails, the copy is kept. Then accounts are discovered again, so the account leaves the list, the Push dialog (targets and sources) and Pull at once, with no restart.
- **What is kept:** `osrs_backups/<key>/`, always.
- **Interface:** `delete_account(fs, l, a, DeleteParts { game, copy })` takes the confirmed parts and reports which it removed (`Subject::Deleted { account, game, copy }`).
- **Undoing it:** after the account logs in again and the game recreates the folder, the user can restore a backup to the copy (Task 12s) and push it.

**Refused, and nothing deleted, when:**
- the game for that place is running (the same guard as push), but only when the game folder is confirmed; a copy-only delete doesn't need the game closed
- none of the confirmed folders exists any more
- a path is not exactly `<users root>/<decimal id>`, or `<sync folder>/current/<key>` with a valid key (never `current/` itself)
- the account is open in the editor with unsaved changes (the user must Save or Discard first)

If the account is open with no unsaved changes, the editor closes it once its folder (game folder or copy) is deleted.

**Report:** a Results line "<display name>: deleted users/<id>/ and current/<key>/" (or just the part that existed), or the reason it was refused.

**Root cause of the stale Pull/Push report (Task 12r):** no cache was found. `pull`/`push` call `discover()` fresh, RootFs caches nothing but the su mode and the root check, and the editor re-reads the accounts after every delete. What still named the deleted account was its kept `current/<key>/` copy: it stayed in the account list and in Push's "Copy from" list. Older runs in Results, which a restart clears, also still named it. See `task-12s-report.md`.

### Verification

- **Tests (MemFs):**
  - delete removes the game folder and the copy, and keeps the backups
  - a copy-only delete skips the game-running check
  - the copy path is validated
  - delete is refused for each case above
  - the RootFs delete script quotes the path
- **Harness tests:**
  - "Delete…" needs the tick before the button enables
  - Cancel deletes nothing
  - the account disappears from the list after delete
  - after delete, Pull leaves it out and the Push dialog offers it neither as a target nor as a source, without a restart
  - an account with only a copy has "Delete…"
  - the layout test still passes at all three sizes
- **On the phone (user):**
  - pull/push still work for the main accounts

## Addendum (2026-12-07): Restore from backups (Task 12s)

**The user's requests:**
- "Also would it be possible to restore from a backup made in the app?"
- "When we restore from a backup make sure it backups whatever is in current instead of overwriting it."

**What the backups are:** `osrs_backups/<key>/<stem>_<YYYYMMDD_HHMMSS>[_N].dat`. Pull writes them (the old copy), Push and Save write them (the old game file), and so do copy saves. Only files whose names parse as `<entryswaps|entryswapsalt|preferences2>_<timestamp>[_N].dat` are offered (`osrs_sync::parse_backup_name`). Folders named like a backup, other names, and the old script's names such as `entryswaps_u0_<timestamp>.dat` are left out. Only account keys (`AccountId::from_key`) count: an opened plain folder's `osrs_backups/<folder name>/` never does.

> **UTC names (2026-12-10):** new backup names hold UTC, marked with a `Z`: `<stem>_<YYYYMMDD_HHMMSS>Z[_N].dat`, e.g. `preferences2_20261025_013000Z.dat` and `entryswaps_20261025_013000Z_2.dat`. Old names without the `Z` still parse, as the device's local time: a time in the hour that comes twice takes its earlier instant, a time the clock skipped is moved on by the gap. Everything that orders or compares backups (the Backups list, the dedupe's newest, retention, the clock-set-back check, restore sets) uses the UTC instant; an old and a new name for the same instant are never one set, and a new backup then takes the next round. Every time shown (the Backups list, the restore line, the Keep backups confirm) is local time, "YYYY-MM-DD HH:MM:SS" as before. This fixes the DST ordering problem (P10): when clocks went back, a later backup in the repeated hour was named, and sorted, as older.

**Where:**
- Each account row on the Sync screen gets "Backups…" (accessible name "Show backups of <display name>") when `osrs_backups/<key>/` has at least one such backup. It sits beside "Game folder" and "Copy in current/".
- Accounts with only backups left (no game folder on this side, no copy) are listed as "<display name> (backups only)". Their rows have just "Backups…": no Open and no Delete, and they are no Push source.
- Their name comes from the newest `preferences2` backup that has one. `read_names` falls back game folder → copy → preferences2 backups, newest first, so `display_names` applies the same rules (duplicates, "… 1234").
- `accounts_with_backups(fs, l)` lists them. It is read with the other accounts, only when the sync folder is known.

**The Backups list:**
- A list dialog titled "Backups of <name>". It shows the backup folder's full path (wrapped), then one row per set, newest first.
- A set is the files sharing a timestamp and `_N` suffix. Every operation that backs up files (Pull, Push, Save, restore) picks one round, free for all of its files, and uses it for each of them, so a set always comes from one operation. A game save backs up the game files in one round and the copy's files in the next, shown as "… (2)".
- Each row is a button with the time ("2026-12-07 18:52:04", accessible name "Restore from …"), with each file and its size beneath ("entryswaps.dat (1234 B)").
- It scrolls, Cancel closes it, and it fits 360 px.

**Restore:**
- Tapping a set opens the confirm "Restore these files to <name>'s copy in current/?". It lists the files and says the copy's current files are backed up first and that nothing is written to the game. The buttons are "Restore" and "Cancel".
- `osrs_sync::restore(fs, l, a, set, now)` does it in strict order and stops at the first failure:
  1. It reads every backup in the set. A failed read means nothing is written.
  2. It makes `current/<key>/` if missing, then backs up every copy file it will overwrite into `osrs_backups/<key>/` with the usual naming, in one round free for all of them. No backup is ever overwritten, the set being restored included: a clash moves the round to `_2`, `_3`, …. A file the copy doesn't have needs no backup. If any backup fails, nothing is written, and the failure line names the file and ends "nothing restored".
  3. Only then does it write the files, under the game's names. The first failed write stops it, and the run fails. Its summary never says to push: "<name>: restore stopped at <file>; restored <files done>. Your previous files are in osrs_backups/<key>/ (<backups made>). Don't push until this is fixed."
- It never writes into a game folder, so the game may run.
- **Report, in order:**
  - "backed up <file> -> osrs_backups/<key>/<backup name>" for each backup
  - "Restored <file> to current/<key>/" for each file
  - "<name>: restored <files> from <time> to current/<key>/. Push to put them in the game."
  - The Results title is "Restore <name>".
- **Refused, with nothing done:**
  - when a file of the set is not directly in `osrs_backups/<key>/`, or its name doesn't parse as its kind with the set's time and round, or a kind repeats, or the set is empty (`Refused::BadPath`)
  - when the copy folder isn't exactly `<sync folder>/current/<key>`
  - in the editor, while that account's copy is open with unsaved changes
- Without root, it reports "No root access" and writes nothing.
- **Afterwards:** a clean open session on that copy is read again, but only if it is still open and clean once the restore finishes. If it was edited meanwhile, its edits are kept and Results adds "<name>: your open copy has unsaved edits and was not reloaded; Discard to see the restored files." The accounts and names are read again, so a backups-only account becomes a copy account.

**Interfaces:**
- `list_backups(fs, l, a) -> Vec<BackupSet { at, round, files: Vec<(FileKind, PathBuf, u64)> }>`. `round` was added to the brief's shape.
- `restore(fs, l, a, &set, now) -> Result<Report, Refused>`
- `accounts_with_backups(fs, l)`
- `Subject::BackedUp { name, to }`, `Subject::Restored { account, files, at }` and `Subject::RestoreStopped { account, file, done, backups }`
- `backup::BackupTo { dir, round }` (`BackupTo::free`, `backup_to`): one round per operation

## Addendum (2026-12-07): remove or delete an account, simpler push, live text, back button

**Source:** the user, 2026-12-07, with four phone screenshots:
- "Allow me to remove an acount from the sync, or even the option to permanently delete it."
- "Removing an account means not showing even it's backups, game folder and current. Should be reversible. Or permanently, which deletes everything for that jagex account"
- On the push dialog: "Keep it simple. Select one specific account, or the each own copy bullet, and then the accounts listed to do that push action."
- "is it possible to dynamically search for an item? If so, also apply it to the search in the bank interface. Allow me to clear a search. More quickly."
- On the Backups list: "it didn't account for the on screen navigation buttons at the bottom of the screen."
- "Is it possible to make navigation buttons usable in this app? E.g. navigating back from a dialog closes that"

**Remove (reversible):**
- Each account row gets "Remove…" (accessible name "Remove <name>"). It opens the confirm "Remove <name>?":
  - "It is hidden from the app, and Pull and Push skip it. Nothing is deleted: its game folder, copy and backups stay as they are."
  - "Bring it back under Removed accounts."
  - Buttons "Remove" and "Cancel".
- The removed keys are kept in `<sync folder>/removed-accounts.txt`, one account key per line, written through `Fs` (root on the phone). The file is in the sync folder, so the choice survives a reinstall. Lines that aren't account keys are ignored and dropped on the next write. A missing file means none removed.
- A removed account is left out everywhere:
  - its row
  - the Push dialog (as a source and as a target)
  - Pull and Push, including their discovery (`osrs_sync` filters by the removed list it is given)
  - the status rows
  - the Game files open list
- It is still removed after the game writes its folder again.
- At the bottom of the Sync screen, a folded section "Removed accounts (N)" lists each removed account by name. Each has "Bring back" (accessible name "Bring back <name>") and "Delete…". The section is absent when none are removed.
- Removing is refused while that account is open in the editor with unsaved changes: "Save or discard <name>'s changes first." A clean open session on it is closed.
- Without root, or when the file can't be written, it reports the failure in Results and changes nothing.

**Delete (permanent):**
- Delete now deletes everything for that Jagex account on this device:
  - its game folder (if it is on this side)
  - its copy in `current/<key>/`
  - its backups in `osrs_backups/<key>/`
  - its line in `removed-accounts.txt`
- The dialog's title is "Delete <name> permanently". It lists every folder it will delete with its contents, as now. It says the deletion can't be undone, including the backups, and keeps the "I understand this can't be undone" tick.
- The per-part choice is gone.
- The backups folder path is validated exactly, as `<sync>/osrs_backups/<key>`.
- "(backups only)" accounts and removed accounts get "Delete…" too.
- A copy-only account of the other side still says its game folder there is not touched.
- The game-running check applies only when a game folder is in the delete.
- Afterwards the account is gone from every list at once.

**Push dialog:**
- The "Each to itself" and "This account to all" buttons are removed.
- The dialog is "Copy from" (radio: "Each account's own copy", or one account's copy), then "To these accounts" (tick boxes, all ticked when it opens), then Next and Cancel.

**Live text and quick clear:**
- The phone's text dialog sends every change to the app as you type, so lists filter live. This applies to every field.
- The dialog sits at the top of the screen, below the status bar, so results show between it and the keyboard.
- Its buttons are "Clear" (empties the box and keeps it open), "Cancel" (puts back the text from before the dialog opened) and "OK". The keyboard's Done means OK.
- Every text field, on phone and desktop, shows a "×" button at its right end when it has text. It is at least 32 px, with accessible name "Clear <hint>". Tapping it empties the field without opening the dialog.

**Dialogs and the system bars:** every modal dialog is placed and sized within the safe area: the screen less the status bar, display cutout and navigation bar. A tall list scrolls above the navigation buttons.

**Back button (Android):**
- Back arrives as egui `Key::BrowserBack`. One press does one step:
  1. If a dialog, popup or menu is open, it closes the topmost, as Cancel would.
  2. Otherwise, if the tab isn't Sync, it switches to Sync.
  3. Otherwise it moves the app to the background (`Activity.moveTaskToBack(true)`).
- Back never discards unsaved edits and never confirms a dialog.
- While a run is in progress, Back does nothing.
- In the native text dialog, Back cancels it.

## Addendum (2026-12-07, later): search vs add; the add dialog; backdrops

**Source:** the user, 2026-12-07, with four phone screenshots:
- "for ground items, probably a separate search to search current items is fine, but also a add button, and the add button dynamically searches like how the search in bank works, e.g. I type bands and it shows all those relevant item IDs matching that. Do the same for menu swaps."
- The user approved the proposal: "Add should just open a dialog with dynamic search of to be added items. Should give enough space since it's always displayed at the top like how it does right now."
- "if a dialog is open, drawn above other elements, it should do a backdrop and those elements behind it shouldn't be clickable"

**Search and Add are separate.** The Bank picker, Ground items and Swaps each keep their search field, which filters what is already listed, live, with the ×. Adding goes through an **Add…** button that opens the add dialog.
- Ground items: the "Name to hide" field and the Hide button are replaced by "Add…".
- Swaps: the New swap panel's name field and suggestion chips are replaced by "Add…".
- Bank: the picker's "Search items" field and result list are replaced by "Add…". It is shown where the picker's field was, under "Add to <tag>".

**The add dialog:**
- It sits at the top, like the text dialog: below the status bar, inside the safe area, above the keyboard.
- It has a title, a text box with live typing, and under it a scrolling result list filling the room down to the buttons.
- The buttons are "Clear" and "Done". Back, and a tap outside the dialog, close it like Done. What was already added stays added.
- Each result row shows the item's sprite (36×32, from the RuneLite icon cache when it has one), its name, and its id in muted text on the right. A row is at least 40 px tall.
- The results update with every keystroke, at most 50. The matching is done by the app, as now (`ItemDb::search` for items, `name_suggestions` for swaps).
- With an empty box it shows a one-line hint instead of results.
- **Tapping a row:**
  - **Bank** "Add to <tag>": adds the item to the tag. The dialog stays open, the row shows a ✓, and tapping a ✓ row again does nothing. Duplicates are allowed, as elsewhere, by adding again from the grid menu.
  - **Ground items:** hides that item's name. The dialog stays open with a ✓ on the row.
    - The list's first row is always "Hide “<typed text>”" when the box isn't empty, so wildcards like `Bandos*` and names that aren't items still work.
    - Adding a name that is already hidden shows a ✓ and changes nothing.
  - **Swaps:** picks that name and closes the dialog. The New swap panel opens with the name filled in, showing its menu as now.
    - The first row is "Use “<typed text>”" when the box isn't empty, for NPCs and objects that aren't suggested.
- **On the desktop**, the same dialog is an egui modal, with the field focused, the same rows and the same buttons.
- **On the phone** it is a native dialog in the same look as the text dialog. The app sends each update's rows (label, id, sprite file path or none, ticked) and receives row taps through the same event queue.

**Backdrops:**
- Every dialog dims what is behind it with the app's backdrop colour, and nothing behind it can be tapped while it is open.
- This covers the egui modals and the phone's native text and add dialogs.
- It reverses the earlier call to drop the dim from the text dialog. The search list behind it stays visible through the dim.
- A tap outside a native dialog only closes it: the text dialog keeps the typed text, as now, and the add dialog closes as Done. The tap never reaches the app behind.

## Addendum (2026-12-07, evening): typing in place; add buttons; one wording

**Source:** the user, 2026-12-07:
- "When I search for an item I want to type into the type box that's already present such as on swaps and ground items. Adding a new item should open a dialog with the dynamic search filter. So + swap should open that dialog instead of drawing additional buttons to choose. Also we should make our wording on the app consistent."
- They approved the proposal below with "Yes".

**Typing in place (phone):** tapping a text field never opens a popup.
- The app lays the phone's own text field exactly over the on-screen box: same rect, same look (colours, RuneScape font, size, padding), with the cursor in it. The keyboard comes up, so suggestions and autocorrect work.
- Every change reaches the app as you type, so lists filter live. This applies to every text field: the search boxes, tag names and option names. The add dialog is the only popup left.
- If the box moves or is resized while typing (scrolling, the keyboard resizing the window, rotation), the native field follows it. If the box leaves the screen, typing ends.
- **Typing ends**, keeping the text, on the keyboard's ✓, on Back, or on a tap anywhere outside the field. That tap then acts as a normal tap on what is under it. For example, tapping a list row while typing in the search box works at once.
- The × inside the box still clears it, and keeps typing going if it was.
- The desktop is unchanged (egui text fields).
- The native text dialog (Clear, Cancel, OK) is removed.

**Add buttons open the add dialog directly:**
- Swaps' "+ swap" opens the add dialog straight away. Picking a name closes it and shows the New swap panel with that name and its menu. The panel no longer has an Add… button.
- Ground items' Add… opens it the same way, under its new label.

**One wording rule:**
- Buttons that add start with "+". The add dialog's title is the button's text without the "+".
- "…" ends only labels that open a confirmation or a choice first (Delete…, Remove…, Backups…, Push…).
- Search boxes read "Search …".

| Where | Label | Add dialog title |
|---|---|---|
| Bank | "+ Add items" | "Add items to <tag>" |
| Ground items | "+ Hide items" | "Hide items" |
| Swaps | "+ New swap" | "New swap" |
| Bank item | "+ New bank swap" (its chooser is unchanged) | — |
| Swaps search | "Search swaps" | — |
| Ground search | "Search hidden items" (unchanged) | — |

Accessible names follow the labels.

## Addendum (2026-12-09): drafts, backup retention, clean history

**Source:** the user's answers to the review's open questions, 2026-12-09:
- "1. yes clean the git history. 2. yes save drafts"
- "3. the user decides. either forever or the last n backups. n is customizable, but can never be lower than 5. if n is lower than the current backups it's important to show the user they will lose backups after that date"

**Drafts of unsaved edits:**
- **When a draft is written:** whenever the app is about to lose its process with unsaved edits. On Android that is pause or stop; on the desktop it is close. It is also written at most every 30 s while edits are unsaved, so a kill is covered.
- **Where:** the app's private storage, not the sync folder.
- **What a draft holds:** the source (game folder or copy, and which account), the time, and for each changed file the edited bytes plus the bytes the session was opened from and their hash (format 2, 2026-12-16; format 1 drafts held only the hash and still read).
- **When it is removed:** after a Save or a Discard. Opening another source with no unsaved edits doesn't remove it.
- **On start:** if a draft exists, the app asks "Restore unsaved edits to <name>'s <game folder|copy> from <time>?", with "Restore" and "Discard draft".
  - **Restore** opens that source and applies the draft's bytes as unsaved edits.
  - **The source changed since:** if its files no longer match the hash, Restore merges the draft's edits with the newer file three ways, as Keep my edits does (the opened-from bytes are the base). A clean merge is said per file; where both changed the same tag or menu, the dialog names the clashes and offers "Keep my edits" (the draft's of these, with the game's other changes) and "Use the game's" (the draft's edits to those files dropped, from the draft file too; files skipped for now stay drafted for a later start, so with nothing else to restore nothing opens, and with nothing left at all the draft is discarded). A draft without usable opened-from bytes (format 1, or damaged, which is logged) can't be merged: the dialog says so, and Restore applies it over the newer files. Save keeps the usual backups.
  - **Discard draft** deletes it.
- There is one draft per source: a new draft replaces only its own source's draft, and Save and Discard remove only their source's draft. At start every draft is asked about, one after another, oldest first.

**Backup retention:**
- **The setting:** the Sync screen has "Keep backups", either "Forever" (the default) or "The last N". N is at least 5, default 20. It is stored in `<sync folder>/backup-retention.txt`, so the phone and the PC share it.
- **What N counts:** backup files per account per file kind (entryswaps, entryswapsalt, preferences2), not sets.
- **Choosing a smaller N:** if any account then has more backups of a kind than N, a confirm lists what would be lost before anything is deleted:
  - each account and kind, and how many files
  - "backups from <date of the newest backup that would be deleted> and older will be deleted"
  - Changed 2026-12-10 (R9 review): the date is given per account and kind, on each line ("…, from <date> and older"), not once for all, since the user asked to "show the user they will lose backups after that date" and each account's cut-off differs.
  - buttons "Delete old backups" and "Cancel"; Cancel keeps the old setting
- **After every operation that makes backups:** the oldest backups beyond N of each account and kind are deleted. A backup made by the current operation is never deleted, and the report lists what was removed.
- Only files whose names parse as backups are counted or deleted.
- **Sets can be partial:** a file whose newest backup already holds the same bytes is not backed up again (C9), so a backup set lists only the files that changed in that run. Restoring set N restores those files; the others stay as they are.
- **Details settled when it was built (R9, 2026-12-10):**
  - The file holds `forever` or `last <N>`. Anything else, an N below 5 included, or a file that can't be read, counts as Forever (nothing is deleted on its word) and is logged; the screen shows Forever.
  - Removed accounts (`removed-accounts.txt`) are left alone: their backups are neither counted by the confirm nor deleted while they are removed.
  - After an operation, only the accounts it backed up are pruned (the others were pruned when the setting was saved). A backup the operation pointed to as already there (C9) is kept too.
  - The confirm deletes only what it listed: if more would go by the time it is confirmed, those wait for the next prune.
  - Before saving a setting, the backups are listed strictly: if the backups folder, an account's folder or a backup can't be read, nothing is saved or deleted, and Results says so.
  - A restore keeps the set it restored from, however old, through its own prune.
  - A clock set back (2026-12-10, final review): backups are named by the device's clock (in UTC since the 2026-12-10 UTC names; see "What the backups are"), so a fresh backup named older than the newest N would be deleted by the next run. When a backup the operation made is not among the newest N of its account and kind, none of that account's backups of that kind are deleted, and Results says "<label>: no old backups of <file> deleted: the backup just made is older than the ones kept (is the clock right?)".
  - Pruning an account's backups folder also removes temporary files a crash left there mid backup (2026-12-10, final review): plain files named exactly `<backup name>.osrs-tmp`, last modified at least 10 minutes ago (one whose age can't be told is kept). This is only logged.
  - An old backup that can't be deleted after an operation (a locked file) is a failed line in Results ("Could not delete the old backup <path>: <why>"), but the operation itself still succeeded: a Save is read back, its draft goes, and "Save and push" pushes.
  - **Bringing back a removed account** under "The last N": if that would leave it with more backups of a kind than N, the same confirm asks first, for that account only, saying that bringing it back deletes them. "Delete old backups" brings it back and deletes them; Cancel keeps it removed and deletes nothing. Under Forever, or with none beyond N, it comes back at once.
  - Bringing back reads the setting strictly (2026-12-10, final review): a `backup-retention.txt` that can't be read or says nothing valid is not taken as Forever here, since the next run might read it and prune unasked. The account stays removed, before the confirm and at it, and Results says "Could not read backup-retention.txt: <why>; <label> is still removed". Everywhere else such a file still counts as Forever.

**Clean history:** real account ids, in-game names and the tracked copies of real game files are removed from the git history and replaced with neutral fixtures. This is done once, after all review fixes are merged, with a full backup of the repo first.

## Addendum (2026-12-09): wording added by the review fixes

**Source:** the review fixes (tasks R2, R3, R5, R7 and R8 of `plans/2026-12-09-review-fixes.md`). This lists the user-facing strings those tasks added or changed, so later changes keep them. Text in `<…>` is filled in: `<name>` a file name, `<key>` an account folder (`<place>-<id>`), `<label>` an account as the Sync screen shows it, `<open>` what is open in the editor (`<label> copy`, `<label> game`, or a folder), `<path>` and `<dir>` paths, `<why>` and `<how>` the reason.

**Saving and the open copy (R3):**
- A save while the session was edited on another screen: "<open>: edits made while saving are kept and not saved yet; Save again to write them."
- A restore into a copy open with unsaved edits: "<label>: your open copy has unsaved edits and was not reloaded; Discard to see the restored files."
- A pull or push that wrote files of a session open with unsaved edits: "<open>: open with unsaved edits, so it was not reloaded; Discard to see the new files. Saving writes your open version over them."
- A reading refused because the open session was edited while it ran: "<open> was edited meanwhile; its edits are kept. Save or Discard them, then try again".
- Discard reads the files again: "Reading <open> again…"; if every read fails: "<open>: its files could not be read again, so what is open is kept (<why>)".
- Text the game's files can't hold: "“<c>” can't be used: the game's files only hold Windows-1252 text." A save refused for it shows "Nothing saved: <the error>"; the log, which never holds the user's text, reads "Nothing saved: text that can't be written as Windows-1252".

**Game menus and fonts (R5, R7):** menus are no longer built unasked at first run.
- None yet: "Game menus not built yet; Refresh menus builds them (until then, options come from the swap file)".
- A newer cache found by the daily check: "Newer game menus are out (cache <id>). Updating downloads a few MB." beside an "Update menus" button.
- The check could not reach the server while menus are saved: the quiet note "Couldn't check for newer menus" (nothing in Results).
- A failed check, build or save: "Could not check for a newer cache: <why>", "Could not build the menus: <why>" or "Could not save the menus: <why>", then "The current menus are kept; <button> tries again." or, with none saved, "No game menus yet (options come from the swap file); <button> tries again." (`<button>` is "Refresh menus" or "Update menus", whichever ran).
- Fonts: "RuneScape fonts not built yet; Refresh fonts builds them (until then, fallback fonts are used)". A failure: "Could not build the fonts: <why>" or "Could not save the fonts: <why>", then "The current fonts are kept; Refresh fonts tries again."

**Sync results (R2, R7):**
- Failure lines start "Could not …" (never "FAILED to"), and say why. The delete dialog's: "Could not list its files: <why>".
- A backup skipped because the newest already holds the same bytes: "Backup already there: <path>"; in a restore: "<name> already backed up: <path>".
- A game folder gone when writing to it: "<key>: <name> not written: its game folder <dir> is gone; log in with it there once first"; for a folder that isn't an account's: "<name> not written: the folder <dir> is gone". Refused before anything runs: "No game folder for <label>; log in with it there once first".
- A game file gone between its check and its read: "<key>: <name> not copied: the game file <path> went away while it was read".
- A damaged game file on pull says how: "it is cut short: …" (the file ends early) or "it is not in the known format: …" (anything else, including bytes after the end). If the game may be running: "<key>: <name> not copied: the game file looked mid-write (<how>). Try again after closing the game."; if it is not running: "<key>: <name> not copied: the game file is damaged (<how>). Your copy is kept as it was."
- Push is all or nothing per account: if any of its copies can't be read or looks damaged, "<key>: nothing pushed: the copy <path> could not be read: <why>" (or "looks damaged (<how>)"), and no file of that account is written.
- A game file with no copy to push over it: "<key>: <name> not pushed: its game folder has it but there is no copy <path>; Pull first to make one".

**Swaps (R7):** the free-text option chip reads "+ custom" (it adds an option).

**Drafts (R8):** `<source>` is "<label>'s game folder", "<label>'s copy", or a folder's path, as the draft recorded it; `<time>` is "YYYY-MM-DD HH:MM".
- The start-up question: "Restore unsaved edits to <source> from <time>?", listing "Unsaved: <name>, …", with "Restore", "Discard draft" and Cancel (which keeps the draft). While the source is read first: "Checking the unsaved edits…".
- The source changed since, merged cleanly: "The game changed <file> since then: Restore puts your edits over its newer version, keeping its other changes." With clashes: "The game changed <file> since then.", "You both changed:", the clashes, "Keep my edits: yours of these are restored, with the game's other changes." and "Use the game's: your draft's edits to <files> are dropped.", with "Keep my edits", "Use the game's", "Discard draft" and Cancel.
- The source changed since, a draft without usable opened-from bytes: "Its files changed since then: Restore puts these edits over the newer files, and Save backs those up as usual."
- The source is gone: the title "Unsaved edits to <source> from <time>", the line "<source> is no longer there, so they can't be restored.", and only "Discard draft" and Cancel.
- Its files could not be read: the same title, "<source> could not be read (<why>), so they can't be restored now. Cancel keeps them for later.", and only "Discard draft" and Cancel.
- A drafted file is restored only where it is read and understood now (or missing then and now). The others are named before the choice: "<name> is not restored: it can't be edited now (<why>).", "<name> is not restored: the file is no longer there." or "<name> is not restored: its draft is damaged.". If none is left: the title "Unsaved edits to <source> from <time>", the line "None of them can be restored.", and only "Discard draft" and Cancel.

**Keep backups (R9):** `<N>` is the number chosen, `<file>` a file name such as `entryswaps.dat`, `<date>` "YYYY-MM-DD HH:MM:SS".
- The panel "Keep backups": "Counted per account and per file (entryswaps, entryswapsalt, preferences2). Pull, Push, Save and Restore delete the oldest beyond N.", a choice of "Forever" or "The last N", the field "N" (numbers only, 20 to start), and "Apply" (enabled when the choice differs from the saved one and is valid). Below 5: "N is at least 5."; a number too big to hold: "N is too large."; either way Apply stays disabled. Without a sync folder: "Choose the bankstander folder first: the setting is kept there."; not read yet: "Not read yet: Refresh reads it.".
- While it runs: "Checking the backups…", then (after the confirm) "Deleting old backups…".
- The confirm: the title "Keep only the last <N> backups?", "Backups that will be deleted:", a line "<label>, <file>: <n> files, from <date> and older" ("1 file") per account and kind (`<date>`: the newest of them), and the buttons "Delete old backups" (red) and Cancel.
- Bringing back a removed account that has more than N: the title "Bring back <label>?", "Keep backups is the last <N>: bringing it back deletes these backups.", the same lines for that account, and "Delete old backups" (red) and Cancel. Results, under "Bring back <label>": "<label> is back." and the deleted lines; a listing that fails: "Could not read the backups: <why>; <label> is still removed".
- Results, under "Keep backups": "Keep backups: Forever" or "Keep backups: the last <N>"; after any run that pruned: "<label>: deleted old backups of <file>: <name>, …". Failures: "Could not save the setting: <why>; nothing deleted", "Could not delete the old backup <path>: <why>", "Could not read the backups: <why>; the setting is not changed", "Could not read removed-accounts.txt: <why>; the setting is not changed", and "…; no old backups deleted" when the listing fails after a confirm.

## Addendum (2026-12-14): review fixes

**Swap files and account names (T2):**
- An entry swap file is damaged when its first line isn't `1` or its bytes don't end in a newline. Push says "<key>: nothing pushed: the copy <path> looks damaged (its first line is not 1)" or "(it is cut short: it does not end in a newline)"; Pull uses the existing wording ("the game file looked mid-write (<how>). Try again after closing the game." / "the game file is damaged (<how>). Your copy is kept as it was."). A file that is just `1` and a newline is valid.
- Pushing another account's preferences2.dat keeps the target's name record exactly (left out if the target has none). If the target's file can't be read: "<key>: nothing pushed: could not read <path> for its account name: <why>"; if either file can't be parsed: "<key>: nothing pushed: could not keep the account name of <path> or <path>: <why>". No file of that account is written.

**Drafts, one per source (T3):**
- Each source's draft is its own file, `drafts/<16 hex digits of a hash of the source>.bin`. The old single `draft.bin` is still offered at start until answered, and removed when answered. If it is restored, its edits are written under the source's own name at once.
- On Android drafts are kept in `<app data>/no_backup/drafts`, so Auto Backup and device transfer leave them out. Drafts in the old `<app data>/drafts` folder are still read at start.
- The drafts are asked about one after another, oldest first, each with the same question. Restore and Discard draft go on to the next draft; Cancel keeps this draft and all that remain, and the start goes on.
- A draft that would replace other unsaved edits (another source is open with edits) can't be restored: the title "Unsaved edits to <source> from <time>", the line "Other unsaved edits are open. Save or discard them first; Cancel keeps this draft for the next start.", and only "Discard draft" and Cancel.
- The old `draft.bin` of a source that also has its own draft file can't be restored (it would overwrite the newer draft): the title "Unsaved edits to <source> from <time>", the line "A newer draft of this source is also kept. Discard this older one, or Cancel to keep both for the next start.", and only "Discard draft" and Cancel.
- A draft that can't be written (a disk error) is tried again at the next write: the periodic one, on pause or stop, and on close. A temporary file it left is removed.

**Failed checks are errors (T4):**
- A check that fails is never shown or acted on as "missing" or "not there". `Fs::is_dir` answers `Ok(false)` only for a path that is missing or not a folder; a failed check (on the phone, a refused or timed-out `su`, or a `stat` error other than "No such file or directory") is an error.
- Game files table: a file that can't be checked shows "couldn't check" (in the failure colour) in place of its size, with the reason in the small line under the file name, instead of "missing". "missing" stays for a file that really isn't there.
- Sync screen: a users folder that can't be listed shows "Could not read the accounts on <profile>: <why>" above the files, and the "No accounts found on <profile>" line is not shown. A users folder that doesn't exist is not a failure.
- Pull: a profile whose accounts can't be listed gets a failed line "Could not read the accounts on <profile>: <why>"; the other profiles are still pulled, and "No account folders found (log in to the game once first)" is not said.
- Push: a target on a profile that can't be listed stops the push with "Could not read the accounts on <profile>, nothing was pushed: <why>".
- Push and Pull: if removed-accounts.txt can't be read, the run fails with one line, "Could not read removed-accounts.txt, nothing was pulled: <why>" (Pull) or "… nothing was pushed: <why>" (Push), and nothing is written. The Sync screen shows "Could not read removed-accounts.txt: <why>" and lists the accounts meanwhile.
- A file write whose folder check fails says "<file> not written: could not check the folder <folder>: <why>", not "its game folder … is gone; log in with it there once first". A Save that can't check whether the account has copies says "Could not check <folder>, so its copy was not brought in line: <why>".
- Delete: a folder check that fails stops the delete with the single failed line "Could not check <folder>: <why>; nothing was deleted" (or "Could not read the accounts on <profile>: <why>; nothing was deleted"); nothing is deleted and the removed line is kept. The dialog's reading step shows the same text (Could not check …, Could not read removed-accounts.txt: <why>) as its refusal. After a folder is deleted, a failed check that it is gone is the failed line "Could not check that <folder> is gone: <why>".

**Backup listings in one root command (T5):**
- Each backups folder is listed in one go (on the phone one root command, whatever the number of backups): the Backups list, the Delete dialog's file lists, the "Keep backups" preview and apply, the prune after an operation, and the accounts known only from backups.
- Only plain files count as backups. A folder or a link named like a backup is not listed, counted or deleted.
- Backups list: a folder that can't be read in full lists no backups, as a folder that can't be read did before.
- "Keep backups" preview and bring-back: an entry that can't be checked is an error, shown as before: "Could not read the backups: <why>". On the PC the reason for an entry that went away mid-listing is "<path> changed while it was listed". On the phone it is "su listing failed: <what stat said>".
- Delete dialog: an entry that can't be checked fails that folder's list, and the reading step's error is shown. Before, the entry was shown without its "/".
- An account's name from its backups is read from at most its 5 newest preferences2 backups, newest first, stopping at the first that has a name.
- Deleting an old backup no longer checks it first; removing it refuses anything but a plain file. Such a refusal is the existing failed line "Could not delete the old backup <path>: <why>".

**Backup and restore integrity (T6):**
- Restore leaves a file alone when the copy already holds exactly the set's bytes: the line "Unchanged: <file> in current/<key>/", no backup and no write. If every file is unchanged nothing is backed up or written and there is no "restored" summary line; the summary names only the files that were written.
- A folder opened on the desktop whose name is an account key (e.g. `u0-123`) but that is not inside `current/` backs up into `osrs_backups/folder-<name>/`, never into that account's own backups. A digits-only folder keeps `osrs_backups/pc-<digits>/`.
- Two operations in the same second never share a round: a round is taken when a backup of any file in the folder has that second and round, so one backup set always comes from one operation.
- A backup name with a leading-zero round (`_02`) or second 60 is not a backup name.

**Warnings before a sync replaces changes (T7):**
- Each account's copy folder holds a sync record, `current/<key>/synced.txt`: one line per file, `<file name> <game hash> <copy hash>` (16 hex digits each, a 64-bit FNV-1a content hash), as the game file and the copy were after the last Pull or Push of that file. A file left "Unchanged" refreshes its line too. Save and Restore don't change it. (Final review: a Save to the game does; see below.) A push from another account's copy changes only the target's game hash; a target with no line for that file gets `-` as its copy hash (not known). An account without a copy folder gets no record (no folder is made for it). The record is written once per account per run.
- A record that is missing, can't be read or has a line it doesn't understand counts as none: nothing is warned about (as on the first run).
- If the record can't be written, Results has the failed line "Could not record the sync state of <key>: <why>", but the run itself succeeded (like a backup that couldn't be pruned). A record that exists but can't be read is left as it is (not written over with this run's lines alone), with the same line.
- Push… → Next first checks the targets ("Checking for changes since the last sync…"). The confirm then names each game file that changed since the last sync and differs from what the push would write, under the unsaved-changes line: "<account>: <file> changed in the game since the last sync; pushing replaces those changes". Push still goes ahead when confirmed.
- Pull and Pull PC first check the copies the same way, of the accounts the pull itself finds (found afresh, removed ones left out). With nothing to say they pull at once, as before. Otherwise they ask first: the title "Replace copies changed since the last sync?" ("Pull without checking every copy?" when only files that could not be checked are listed), one line per copy that changed since the last sync and differs from the game file ("<account>: <file> changed in its copy since the last sync; pulling replaces those changes"), then the files that could not be checked, then "Each copy is backed up before it is replaced.", and the buttons "Pull" (on the PC "Pull PC") and Cancel. Cancel writes nothing.
- A game file Pull would not copy (missing or damaged) and a copy Push would not write (missing, unreadable or damaged) are never named. A file that can't be read during the check is named in the confirm, never taken for unchanged: "<account>: <file> could not be checked: <why>", with the usual Push or Pull and Cancel; the run then handles that file as before (it fails on its own). If removed-accounts.txt can't be read, Pull's check stops: Results shows "Refused: Could not read removed-accounts.txt: <why>" under the run's title, and nothing is written. Without root the check says nothing, and the run reports "No root access" as before.
- `synced.txt` is not a game file: Pull, Push, Restore and the backups go by the three game file names, and a copy folder holding only `synced.txt` is not an account's copy. The Delete dialog lists it with the copy folder, and deleting the copy folder deletes it.

**Sync folder guard (T8):**
- On the desktop, choosing the sync folder (and a folder remembered from an earlier run) that is a `current/` or `osrs_backups/` folder uses its parent instead, so no second `current/` and `osrs_backups/` are made inside. The Sync screen then says "Using <sync folder>: <picked folder> is inside the sync folder." until the next job starts.
- README, Known limits: "No cloud backup: the sync folder is plain files, so for an off-device copy point a folder-sync app at `Documents/bankstander/` on the phone."

**Desktop: closing, screen reader, log file (T9):**
- Closing the window while a job runs is cancelled; the top bar shows "Will close when this finishes: <label>", with the job's busy line unchanged as <label> (e.g. "Will close when this finishes: Pushing to the PC client…"), and the window closes by itself when the job ends. No question is asked. Android is unchanged.
- The Windows build exposes the UI to screen readers (AccessKit). The Android build still has none.
- The Windows build logs Info and above to `%LOCALAPPDATA%\bankstander\log.txt`, beside the drafts folder; past 1 MB the file becomes `log.old.txt` (replacing an older one). The log never holds text the user typed.

**Long backup lists (T10):**
- The Backups list words each set once when it is opened and lays out only the rows in view, so a list of thousands scrolls as fast as a short one. Every row has the height of a set with all three files.
- The Delete dialog does not list the backups folder's files. Under the folder's path it shows "Files that will be deleted:" and "  osrs_backups/<key>/: <N> backup files, <oldest> … <newest>" ("1 backup file" for one): <N> counts every entry in the folder, and the times are the oldest and newest of the names that are backup names, shown as everywhere else. With no name that is a backup name the line is only "  osrs_backups/<key>/: <N> backup files". An empty folder gets no summary line, and the dialog says "  (none)" as before. The game folder and the copy are still listed by name.
- A prune's line in Results is "<account>: deleted <N> old backups of <file>, <oldest> … <newest>" ("1 old backup" for one), the times those backups were made, shown as everywhere else. The names of the deleted files are in the log, one line each, not in Results.

**Final review fixes:**
- A Save to the game updates the sync record: each file whose game file and copy both hold the saved bytes afterwards (both written, or the game file "Unchanged" and its copy already in line or brought in line) gets the line `<file> <hash of the saved bytes> <same hash>`, written once per Save, with the same failed line "Could not record the sync state of <key>: <why>" if it can't be written. A file whose game file or copy wasn't written keeps its old line; an account without a copy folder gets no record. So a game that changes the file after a Save makes Push warn ("changed in the game since the last sync") but not Pull. A Save to a folder of copies (or any other folder) and Restore still don't change the record.
- Push's check leaves out every file of a target the push refuses as a whole (a copy that can't be read or looks damaged, or an account name that can't be kept), not just the file at fault, so the confirm never names a file that won't be written.
- On the phone, a folder listing whose only entry can't be checked (an I/O or SELinux error) fails, never lists the folder as without it.
- The Sync screen's "Could not read removed-accounts.txt: <why>" gives <why> as Results does (e.g. "root access did not answer in time; tap Check again").
- `sync-folder.md`'s folder tree lists `current/<place>-<id>/synced.txt`.

## Addendum (2026-12-15): Keep backups wording, a number field

The owner: "make it a togglable button which says Custom … there shouldn't be an N before the input field … the input field should only accept nummeric values and show only a nummeric keyboard".

- **The choice:** the segmented button reads "Forever" | "Custom" (was "The last N"). A saved `last <n>` shows as Custom with its number.
- **The field:** shown with Custom, with no "N" label; its hint is "5 or more"; 20 to start. It takes ASCII digits only, typed or pasted (anything else is dropped), and typing stops at 4 digits (up to 9999). A longer saved number (e.g. `last 10000`, valid for `retention`) is shown as it is, not cut, and doesn't count as a change. On the phone it brings up the number keyboard (`InputType.TYPE_CLASS_NUMBER`, a digits filter and a length filter on the native field); text fields keep the text keyboard. Below 5: "Keep at least 5 backups." and Apply stays disabled. "N is too large." is gone (typed numbers always fit). Apply, the confirm before backups are deleted and the "×" are unchanged.
- **The note above:** "Counted per account and per file (entryswaps, entryswapsalt, preferences2). With Custom, Pull, Push, Save and Restore keep this many and delete older ones."
- **A setting file that says nothing valid:** Results now says "it doesn't say "forever" or "last <number>" (5 or more)" (was "… last N (N at least 5)"). The file format (`forever` or `last <n>`) is unchanged.
- The confirm ("Keep only the last 5 backups?", "Keep backups is the last 5: bringing it back deletes these backups.") and Results ("Keep backups: the last 5") already name the number, not N, and are unchanged.
- Shared field: `text_input::number_field` (an `Input::Digits(max)` option of the shared field), not a one-off.
