# UX review 1: information architecture and task flows

Lens: structure (screens, what lives where), the core tasks end to end, and terminology.
Evidence: screenshots in `shots/` (by name). Code paths are relative to `crates/bankstander/src/`.

---

## 1. What works well (keep)

- **The three editor screens map onto the game's own objects.** Swaps, Bank and Ground items
  are named after what a player sees in the game, not after the files. The Bank screen looks
  like the in-game bank: a tag strip on the left and an 8-column grid (`phone-08-bank`). A
  player recognises it at once.
- **A primary action bar at the bottom of every editor.** "+ New swap", "+ Add items" and
  "+ Hide items" sit in the same place on each screen and are reachable with a thumb
  (`phone-05`, `phone-08`, `phone-11`). Keep this pattern.
- **The guided "New swap" starts from the game's menu.** It shows the item's real menu in the
  game's order, says "The first is the left-click", and offers per-menu tabs
  (Item/NPC, Worn, Withdraw…) (`phone-07-swaps-guided-add`, `ui/swaps.rs:418-420`). This
  removes the need to know the file syntax. It is the best flow in the app.
- **Chips make the swap state readable.** The gold bar marks the left-click and dashed chips
  mark deprioritised options (`phone-05-swaps`, Baker), so a list can be scanned without
  opening anything.
- **Safety is designed in.** Every write is confirmed. The confirm names the target and says
  "Each file is backed up before it is replaced" (`phone-02`). Push warns that unsaved edits
  are not included and offers "Save and push" (`phone-04`). Delete has a tick-to-confirm
  danger dialog. Unsaved edits are kept as drafts and offered again at the next start
  (`ui/sync/dialogs.rs:452`). Keep all of this. Users trust a tool that edits game files
  because of it.
- **A cross-link where players think in items.** Tapping an item in the bank opens "Bank swaps"
  for that item (`phone-09`). That matches how a player thinks ("this item, in the bank").
- **Search plus category filters on Swaps** (`phone-05`), and a "Hide “ranarr”" wildcard row
  in the hide dialog (`phone-12`).
- **The Android Back button returns to Sync** from any screen (`app.rs:508`), which is a
  predictable home.

---

## 2. Findings

### High

**H1. Editor screens never say which account you are editing.**
The top bar shows only the tabs and "1 unsaved" (`app.rs:380-398`). On Swaps, Bank and Ground
nothing says "Test Main · u0 copy" (`phone-05`, `phone-08`, `phone-11`, `desktop-05`). The app
has 4+ accounts, two editable sources per account (game folder or copy), and Push copies one
account's files over others. A user who opened the wrong account edits it with no visual cue.
The spec lists "Mixing up which current/ copy belongs to which account" as an anti-goal
(`docs/.../2026-12-03-bankstander-accounts-design.md`), but the editor screens don't guard
against it.

**H2. Save lives only on the Sync screen; "1 unsaved" is a label, not a control.**
`screen_bar` draws "N unsaved" as a plain `Label` (`app.rs:393-394`). To save a swap edit the
user must: tap Sync, find Save (top panel), tap Save, then confirm Save (`phone-02`), which is
**3 taps plus a screen switch** for the most frequent action. Getting the edit into the game
from a copy adds Push… (below the account list, so you scroll on a phone:
`phone-01` vs `phone-01b`), the radio choice, Next, and "Save and push" (`phone-03`, `phone-04`).
Full walk for task (a) on the phone, from a copy:

| # | Step | Where |
|---|------|-------|
| 1 | Sync tab, tap "Copy in current/" of the right account | Sync |
| 2 | Swaps tab | top bar |
| 3 | Search, type name | Swaps |
| 4 | Find the right line among same-name lines (see H5) | Swaps |
| 5 | Edit | line |
| 6 | Drag or tap to reorder | edit mode |
| 7 | Done | line |
| 8 | Sync tab | top bar |
| 9 | Scroll past the accounts to SYNC, Push… | Sync |
| 10 | Pick "Copy from", tick accounts, Next | dialog |
| 11 | "Save and push" | confirm |

That is about 11 actions and 3 screen switches for a one-option swap change. Editing the
**game folder** directly is shorter (save writes to the game), but the UI does not explain that
"Game folder" means "edit live" and "Copy in current/" means "edit offline, then push" (see H4).

**H3. Each session starts with nothing open.**
`after_draft` only reads the accounts. Nothing is reopened, unless a desktop start folder or a
draft is given (`ui/sync/mod.rs:776-784`). Every time, the user must go to Sync, find the
account and choose between two buttons before any editor works. Until then Swaps says "Open a
folder on the Sync screen first." (`app.rs:601`). That wording is also wrong on the phone,
which has no folders to open. Bank and Ground say "Open game files or a folder on the Sync
screen." (`ui/bank/mod.rs:32`, `ui/ground.rs:24`). The two messages are inconsistent and give
no shortcut. Reopening the last-opened source (or offering it as one tap) would remove a step
from every session.

**H4. The account list's buttons are unlabelled nouns with unclear consequences.**
Each account shows "Game folder", "Copy in current/", "Remove…" and a red "Delete…" on its own
row. On the phone that is **4 rows of buttons per account**, so 4 accounts take a full screen
(`phone-01`). On desktop the Sync panel is pushed below the fold (`desktop-01`, `laptop-01`).
Problems:
- "Game folder" and "Copy in current/" are **opening** actions but read like locations. Their
  accessible names say "Open … game folder" / "Open … copy" (`ui/sync/mod.rs:1862-1865`); the
  visible text does not.
- Nothing explains the difference: Game folder = edit what the game uses now (close the game,
  save writes live); Copy = an offline working copy that only reaches the game through Push.
  That one distinction drives the whole save/push model and it is never stated.
- `current/` is an implementation detail (a folder name) used as a label. A player thinks
  "my saved copy" or "snapshot", not `current/`.
- The open account is not marked in the list. "Test Main · u0" row (`phone-01`) looks
  identical to the others while its copy is open above.
- A destructive red "Delete…" repeats 4 times at the same visual weight as the open
  buttons, on rows that are tapped often. Remove… versus Delete… is a subtle distinction
  (hide versus erase, `ui/sync/mod.rs:228-239`) for two adjacent buttons.

**H5. Swap lines with the same name have no context label.**
A search for "Battlestaff" returns 5 lines that all read "Battlestaff": deposit, shop, inventory
and withdraw lines (`phone-06-swaps-edit-mode`). The only way to tell them apart is to read
the options. The category filter (Withdraw/Deposit/Shop…) exists, but the line itself never
says "Bank · Deposit" or "Shop". Since one item has up to six separate menus (the "+ New swap"
tabs, `ui/swaps.rs:94-99`), this is the main source of "which one do I edit?" friction in
task (a).

**H6. A tap in the browse list changes data.**
The hint says "Tap an option to deprioritise it, drag to reorder" (`ui/swaps.rs:299`, `phone-05`).
On a phone the list is scrolled with the same finger, so a stray tap or a short drag deprioritises
an option or reorders a line without any edit mode. It can be undone by Discard, but Discard
throws away *all* unsaved edits. Edits in browse mode should require Edit (or at least a
visible undo).

### Medium

**M1. Sync is a catch-all, not a home.**
Top to bottom, the Sync screen holds: Open for editing (status, Save/Discard), Accounts,
Pull/Push, Game files (file sizes in bytes and timestamps), Item list/fonts/menus, Display
(herb labels), Keep backups, Results log, Removed accounts, and the build label with Licences
(`ui/sync/mod.rs:1673-1757`, `phone-01b`). Three kinds of things are mixed here:
(1) session state (open account, save), (2) account and file management (accounts, pull/push,
backups, removed, delete), (3) app settings (item list, fonts, menus, herb labels, retention,
licences). A player looking for "herb labels" (a Bank display option) will not look under "Sync".

**M2. "Game files" duplicates the account list, and its data is hard to use.**
Every account appears a second time with three files, a timestamp and "123456 B" (`phone-01b`).
Byte counts mean nothing to a player. The useful signals are which side is newer (game vs copy),
whether the files are missing or unreadable, and when the last pull happened. "Refresh", which
the empty state tells you to press ("log in to the game once, then Refresh",
`ui/sync/mod.rs:1846`), sits at the bottom of this panel (`:2006`), several screens below the
message on a phone.

**M3. File-level status takes prime space.**
"entryswaps.dat OK / entryswapsalt.dat OK / preferences2.dat OK" fill the top of the home
screen (`phone-01`). When everything is OK this says nothing. "Unsaved: preferences2.dat" is
the file name, not the user's work ("Bank tags changed"). Show file names only on errors.

**M4. The Push dialog and its confirm are file-centric.**
The confirm lists one line per account per file: 12 lines for 4 accounts
(`phone-04-sync-push-confirm`), with the full source label repeated on each line. Summarise
as "Test Main copy → 4 accounts (swaps, alt swaps, bank & ground)" with the file list folded.
In the Push dialog, the default "Each account's own copy" is the opposite of the usual intent
just after editing one account ("put *this* into the game, and maybe into my alts"). The open
account's copy should be preselected when one is open (`ui/sync/dialogs.rs:197`).

**M5. The swap taxonomy differs between filter and creation.**
The filter chips are All / Withdraw / Deposit / Shop / NPC/object / Item (`ui/swaps.rs:81-86`).
The New swap tabs are Item/NPC / Worn / Withdraw / Deposit / Buy / Sell (`:94-99`). "Shop"
against "Buy/Sell", "Worn" missing from the filter, and "Item/NPC" against "NPC/object" + "Item"
make the user learn two maps of the same space. Use one vocabulary in both and use it as the
line context label (H5).

**M6. The bank's tag and item actions are hidden behind hold/right-click.**
Rename, Change icon and Delete a tag, and Remove/Duplicate an item, are only in the long-press
menu (`ui/bank/mod.rs:155-174`). Unlike Swaps and Ground, the Bank screen has **no hint line**
(`phone-08`). A plain tap on an item opens Bank swaps (`phone-09`), but a player's first
guess when tapping an item in a tag tab is "select it / remove it from this tag". The tag
strip shows icons only. The tag name appears only for the open tag, so finding "the slayer
tab" means tapping through icons.

**M7. Desktop first run: two folder concepts and a surprise second picker.**
Desktop has "Open folder…" (a `current/` folder or a game folder) in one panel, and an
"bankstander folder: not chosen / Choose…" in another, below the fold (`desktop-01`). If the
opened folder is not inside a known sync folder, a second picker appears titled "Choose the
bankstander folder (the one holding current/)" (`ui/sync/mod.rs:1932-1961`), or the open
fails with "Choose the bankstander folder first: backups of this folder go there." The user
asked to open one folder and is asked for another, explained in internal terms.

**M8. Restoring a backup is hidden and takes two operations.**
"Backups…" appears per account only when backups exist (`ui/sync/mod.rs:1867`). The dialog
says "Tap a time to restore its files to the copy in current/" (`ui/sync/dialogs.rs:257`).
After confirming, "Nothing is written to the game: push afterwards" (`ui/sync/mod.rs:225`).
So task (f), "undo what I broke in the game", is: find the account → Backups… → tap a time →
confirm → Push… → choose copy → tick account → Next → Push. That is about 8 steps, and the
user must work out that restore and push are two halves of one intent. Offer "Restore to
the game" directly, or end the restore with "Push this to the game now?".

### Low

**L1. Jargon in labels.** "u0" / "u10" are Android user ids. The spec calls them "personal"
and "work" (`accounts-design` §Why; also `FORCE_WARNING`, `ui/sync/mod.rs:235`). Show
"Personal"/"Work" (and "PC"), and keep the ids in a tooltip. "Entry swaps / Alt swaps"
(`ui/swaps.rs:89`): "Alt" means the shift/alt-click menu, so "Shift-click swaps" (or a
one-line hint) is clearer. "Deprioritise" is accurate but long. "Move to bottom" is how
players describe it.

**L2. "Remove" on Ground items means "unhide".** Each row's "Remove" (`ui/ground.rs:216`,
`phone-11`) is correct for the list but reads like "remove the item". "Unhide" or "Show"
says what happens in the game. The list is also the only ground-item concept the screen
offers. The brief mentions highlights, but the screen and code handle only the hidden list
(`ui/ground.rs:1-27`). If highlight is out of scope, name the screen "Hidden ground items",
or say so on it.

**L3. "Edit" takes a full row per swap line** (`phone-05`). With chips already tappable this
doubles the height of the list. An inline pencil icon, or making a tap on the item name
open edit mode, would halve the scrolling.

**L4. Landscape phone** shows one account and the top of the editing panel (`phone-landscape-01`).
The density issue in H4 is worse here.

**L5. Busy and failure messages sit at the top of a long scroll** (`ui/sync/mod.rs:1653-1666`).
A job started from Push… (lower down) reports above the fold, out of view.

---

## 3. Proposals

### P1. "Account switcher + save bar" (keep the 4 tabs; fix the context)  — effort **S–M**

Put the open account and its save state into the top bar on every screen, and make it act.

```
phone, any editor screen
+--------------------------------------------------+
| [Test Main · Personal ▾]   ● 2 unsaved  [Save ▸] |   <- account chip opens a sheet:
|  Sync   Swaps   Bank   Ground                    |      accounts, "Game (live)" / "Copy"
+--------------------------------------------------+
| Search swaps…                [All ▾]             |
| Battlestaff           Bank · Deposit   [✎]       |   <- context tag (H5), pencil (L3)
|  |Deposit-All| Deposit-5  Deposit-10             |
| Battlestaff           Shop · Buy       [✎]       |
|  |Buy 50| Buy 1  Buy 5                           |
...
|               [ + New swap ]                     |
+--------------------------------------------------+

Save ▸  = Save   |  Save and push to the game…  |  Discard…
```

- The account chip answers H1 and opens a bottom sheet listing accounts with one tap to open
  (the last opened one is reopened at start, H3).
- "Save ▸" is a split button: Save (with the existing confirm) or "Save and push…"
  (preselecting this account's copy, M4). This cuts task (a) from about 11 actions to about
  6, with no screen switch.
- Context labels on swap lines (H5) and one vocabulary for filter and creation (M5).
- Trade-offs: the top bar gets crowded on 412 dp. The chip must truncate names, and the
  "unsaved" count collapses to a dot. It does not fix the clutter of the Sync screen by itself.
- Effort: the bar is a few widgets in `app.rs::screen_bar`. It needs `SyncScreen` to expose
  save/push entry points (they exist as `save_confirm`, `open_push`). Context labels need the
  line's `Category`, which the filter already computes. **S** for the bar, **M** with the
  account sheet.

### P2. "Accounts home + Settings" (re-split Sync)  — effort **M**

Split the catch-all Sync screen (M1) into an **Accounts** home and a **Settings** screen
(gear icon), and turn each account into one compact row with an overflow menu.

```
ACCOUNTS (home)                                   SETTINGS (⚙)
+-----------------------------------------------+ +-------------------------------+
| EDITING                                       | | Item list   16 265 items [↻]  |
|  Test Main · Personal — copy   ● 2 unsaved    | | Fonts       RuneScape ✓  [↻]  |
|  [ Save ]  [ Save and push… ]  [ Discard ]    | | Menus       up to date   [↻]  |
|                                               | | Herb labels ☑seeds ☑herbs …   |
| PHONE                         [Pull] [Push…]  | | Keep backups  Forever ▾       |
| ▸ Test Main        Personal  game ✓ copy ✓  ⋮ | | Results log ▸                 |
|   Wwwww…6789       Personal  game ✓ copy ⚠  ⋮ | | Removed accounts (1) ▸        |
|   Test Alt         Work      game ✓ copy ✓  ⋮ | | Licences · build 2026-12-…    |
|                                               | +-------------------------------+
| tap a row: [Edit live (game)] [Edit copy]     |
| ⋮ : Backups… · Remove from list… · Delete…    |
+-----------------------------------------------+
```

- One row per account (not 4), with game/copy freshness as icons instead of byte sizes (M2,
  M3). The open account is marked ▸ (H4). Destructive actions go into ⋮ (H4).
- Tapping a row shows two clearly named choices with one-line explanations: "Edit live
  (the game must be closed; Save writes to the game)" and "Edit copy (safe; Push puts it in
  the game)" (H4). Pull/Push sit in the header of the account list, where they act.
- Backups… in ⋮ ends with "Restore to the game" / "Restore to the copy" (M8).
- Settings collects the app-level items, so herb labels and retention are where people
  look for options.
- Trade-offs: one more top-level destination (5 tabs, or a gear icon in the bar). Moving
  content risks breaking the egui_kittest layout tests (`app_layout_tests.rs`), which will
  need updating. Nothing in the data model changes.
- Effort **M**: the sections are already separate functions (`editing_section`,
  `account_list`, `status_section`, `retention_section`, …). Mostly the work is moving them
  between two `ui()` functions and adding an overflow menu (`widgets::choose_option` exists).

### P3. "Live-first model; copies become snapshots" (simplify the mental model)  — effort **L**

The biggest cognitive cost is the two parallel truths, the game folder and the copy in
`current/`, plus Pull/Push between them. For the main user (a rooted phone that edits the game
directly) the copy is mostly a staging area and a backup. Make the game files the default
thing you edit, and recast the rest:

```
+---------------------------------------------------+
| [Test Main · Personal ▾]        ● unsaved [Save]  |   Save = write to the game
+---------------------------------------------------+   (game must be closed; backup first)
| Swaps | Bank | Ground |                     [⋯]   |
...
⋯ menu (account):
   Copy these settings to other accounts…   (was Push, source = this account)
   Snapshots… (restore a backup or a pulled copy to this account)
   Send to / receive from PC (sync folder)  (was Pull/Push via current/)
```

- "Push" becomes "Copy settings to other accounts…", the way the user thinks of it ("make
  my alts the same as my main"). Pull runs automatically before a save or a copy, as a
  safety snapshot.
- `current/` disappears from the main UI. It remains the PC transfer folder on desktop and
  in the "PC" action.
- Desktop opens the PC client's account folders in the same way, and "Open folder…" stays an
  advanced action.
- Trade-offs: this changes behaviour, not just layout. Editing live while the game runs is the
  risk the copy model avoids. P3 must keep the "close the game first" guard on Save, and the
  Force close offer (`ui/sync/mod.rs:2157`). It removes the "edit offline on the phone, push
  later" workflow as a first-class path. It touches `session.rs`, the sync jobs and many
  tests, so it needs a design spec and the user's sign-off first.
- Effort **L**.

### Desktop note (for the "mobile first vs. desktop" question)

None of the findings above need a ground-up redesign. They are structural, and P1 and P2 fix
them on both form factors. Desktop gains most from a **master–detail** arrangement once P2
exists: the account list as a narrow left rail and the editor on the right, as the Bank
screen already does with its side panel at `WIDE = 720` (`ui/bank/mod.rs:25`). The same
widgets are reused with a width breakpoint. Effort **M** after P2.

```
desktop ≥ 1100 px
+-----------+--------------------------------------------+
| ACCOUNTS  | [Swaps] [Bank] [Ground]   ● 2 unsaved [Save]|
| ▸Test Main|                                             |
|  Wwww…6789|   editor (unchanged)                        |
|  Test Alt |                                             |
| [Pull][Push]                                            |
| ⚙ Settings|                                             |
+-----------+--------------------------------------------+
```

Suggested order: **P1 (S) → P2 (M) → desktop rail (M)**. Decide P3 separately with the user.
