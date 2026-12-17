# Bankstander — design

Date: 2026-12-02. Status: draft for approval.

## Intent

The user plays OSRS mainly on a rooted Android phone (two profiles: user 0 "personal" and user 10 "work"), using the official mobile client. That client keeps menu entry swaps, alt swaps, bank tags and the hidden ground items list in local files. Editing them today means either hand-editing text files on the PC, or starting the official Windows client (the user normally plays on RuneLite on PC) to arrange the bank with a mouse, then copying the files back and forth between the phone and the PC.

The editor makes these changes easy and visual, on the phone and on the PC, and moves the files between them itself.

## Goals

- One native app, written in **Rust with egui/eframe**, that runs on **Android (rooted)** and **Windows**.
- Edit, for one profile at a time:
  - **Menu entry swaps** (`entryswaps.dat`).
  - **Alt/shift swaps** (`entryswapsalt.dat`).
  - **Bank tags** (in `preferences2.dat`), presented like the game:
    - **Tag strip:** a vertical strip of tag icons beside the bank grid. Bank tags are not the horizontal bank tabs, and the UI must not present them that way.
    - **Managing tags:** create, delete, rename and reorder tags (drag in the strip), and change a tag's icon to any item.
    - **Grid:** an 8-column bank grid for the open tag. Drag items to any cell, reorder them, and add items that weren't in the tag before by searching the full item list.
    - **Bank swaps panel:** tapping or clicking an item in the grid opens a panel showing that item's bank menu swaps (withdraw and deposit lines). It edits the same data as the swaps view; there is no second copy.
  - **Hidden ground items** (the item-name list at the end of `preferences2.dat`): add, remove, search.
- Load and save:
  - **Android:** directly from and to the game's profile folders, using root.
  - **Both platforms:** from and to a folder (the repo's `current/`, or the official PC client's folder).
  - Every save backs up first and never overwrites a backup.
- Everything in `preferences2.dat` the editor does not edit is written back unchanged, byte for byte.
- **Sync screen.** A Sync screen moves the files between the game and the sync folder:
  - **Status:** the start screen shows, for each profile and file, whether it exists, its size and its date.
  - **Pull:** both phone profiles → `current/`.
  - **Push:** each copy to its own client, u0's copies to both, or u10's copies to both.
  - **Windows:** the official PC client ↔ `current/*_u0` (including the `osrs_backups/pc/` snapshot on pull).
  - **Sort:** a "Sort A–Z" button in the swaps view.
  - **Safety rules:** backups before every overwrite, never overwriting a backup, owner/permission/SELinux fixing, and a summary of missing or failed files.
  - **Game running:** refuse to push while the game is running.
  - **Moving `current/` to the PC:** unchanged. The user copies the folder, and git stays on the PC.
- **Moving files never depends on understanding them.**
  - **Byte-for-byte:** pull, push, backups and status copy files as-is, without parsing. They keep working for any file version a future game update writes.
  - **Editing is gated:** it requires the file to parse as a known version. An unknown version, unknown record type, or any parse failure turns editing off for that file only, with a message naming the file and what was not understood. Moving it keeps working.
    *Superseded (2026-12-17):* a file in an unknown version that reads cleanly opens read only, and the app asks once: "Continue" makes that file kind in that version editable for every account, now and later (kept in the settings folder's `versions.txt`); "Not now" keeps it read only until "Edit anyway…". A save, copy or push never changes a file in an unknown or unaccepted version (checked at the write); a restore may. A file that doesn't parse stays locked as above.

## Non-goals

- Replacing the official PC client. It stays the user's real-time bank arranger.
- Editing the other ~467 client settings in `preferences2.dat`. They are not labelled and are passed through untouched.
- RuneLite import/compare (later project 3). Copying only tags (or only swaps) between profiles without carrying settings (later project 2). The file-format code should be written so those can reuse it.
- iOS, macOS, Linux desktop.

## Anti-goals (failure even if it "works")

- A saved `preferences2.dat` that the game rejects, resets, or that silently loses settings. That would cost the user their bank tags and client settings.
- Writing game files while the game is running. The game overwrites them on exit and the edits are lost.
- Files written into `/data/user/N/...` with the wrong owner or SELinux label, so the app can't read them.
- A UI where bank tags look like bank tabs, or where bank swaps exist in two places that can disagree.

## Constraints and known facts

### Paths

| Profile | Folder |
|---|---|
| u0 | `/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/<account id>/` |
| u10 | `/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/<account id>/` |
| Official PC client | `%LOCALAPPDATA%\Jagex\Old School Runescape\users\<account id>\` |
| Working copies | `current/<name>_u0.dat` / `current/<name>_u10.dat` in the sync folder; on the phone `/storage/emulated/0/Documents/bankstander/current/` |

The user folder IDs are fixed per account. They should be configurable. Files written as root must take the owner and group of their folder, mode 600, then `restorecon`. Backups go to `osrs_backups/<u0|u10|pc>/<name>_<YYYYmmdd_HHMMSS>[_N].dat`.

> **2026-12-10:** backup names now hold UTC with a `Z` (`<name>_<YYYYmmdd_HHMMSS>Z[_N].dat`). Old names without the `Z` still read, as local time, and the app shows every backup time in local time. This fixes the DST ordering problem (P10). See the accounts spec, "What the backups are".

### `entryswaps.dat` / `entryswapsalt.dat` (text)

- **Layout:** the first line is a format version (`1`). Each following line is `Name,Option1,Option2,...`. The first option is the left-click action. The client writes LF line endings, and the editor writes LF with a final newline.
- **One line per exact menu (an item, NPC or object plus the exact set of options it shows).** The same name can therefore have several lines. For example, bank items have one line per custom withdraw-X amount (`Withdraw-14`, `Withdraw-500`, …) and variants with `Placeholder` or `Remove from tag`. The client falls back to any saved order for an item when no line matches exactly. **These lines must never be pruned as duplicates.** Only exact duplicate lines are safe to remove.
- **Two lines with the same name and the same set of options are the same menu.** Saving must never produce two of those; adding one replaces the other.
- **Short lines work (confirmed by the user in game).** A line may name only some of a menu's options, e.g. `Avantoe,Deposit-All` or `Explorer's ring 4,Teleport`. The client puts the named options at the top, in that order, and leaves the rest in default order. The user writes these by hand, and the editor creates them:
  - **Adding a swap:** in the swaps view or the bank swaps panel, the user picks the option(s) that should come first, and the editor writes a short line.
  - **Editing:** if a short line with the same name and the same option set already exists, the editor edits that line instead of adding another.
  - **Short and full lines for one name:** these live side by side, and the editor never merges or deletes one because the other exists. Which one wins in game when both match isn't known.
- **Choosing options for a new line:** the panel offers the options already used in that name's lines, the usual bank options (`Withdraw-1/5/10/X/All/All-but-1`, `Deposit-1/5/10/X/All`), and free text.
- **A `-` prefix on an option (`-Talk-to`) hides that option from the game's menu** (the official swapper's eye, "Hide/show entry"; its arrows only reorder, which the file stores as the order). The editor keeps it, keeps the option in its place, and toggles it with an eye on the option's row ("Hide in the game's menu" / "Show in the game's menu"); a hidden option is shown dimmed and struck through, and the left-click is the first option that isn't hidden.
- **Alt swaps** use the same format; in practice each line has a single option (for example `Crafting cape(t),Wear`).
- **Line order:** the game doesn't need a particular order. The editor keeps file order and offers an A–Z sort: stable, case-insensitive on the name, header kept.

### `preferences2.dat` (binary, big-endian), decoded 2026-12-02

```
u8   version (5)
u16  record count
record × count, keys in strictly ascending order:
  u16 key, u8 type
    type 0: i32
    type 2: string, NUL-terminated, cp1252 (e.g. 0xA0 non-breaking space)
    type 5: u16 n, u8 subtype, n × i32
tail:
  4 bytes 00 01 00 03   (meaning unknown; preserve)
  u16 n, then n NUL-terminated cp1252 item names   = hidden ground items
```

- **Checked against both phone profiles and the official PC client file:** all three parse exactly to the end of the file.
- **Other types:** no type other than 0, 2 and 5 has been seen. The parser must fail loudly on an unknown type (and the editor then refuse to edit), never guess.

#### Bank tag records (20 slots, `s` = 0..19)

| Key | Content |
|---|---|
| `0x0565 + i` (i = 0..19) | display order: the slot shown at position i, `-1` = empty |
| `0x057a + s` | tag name (type 2); kept exactly, trailing spaces included (one real name is `"farming "`) |
| `0x058e + s` | icon item ID (type 0) |
| `0x05a2 + 3s` | item IDs (type 5, subtype 1) |
| `0x05a3 + 3s` | per item, values 0–7: **believed** to be the column |
| `0x05a4 + 3s` | per item, small values: **believed** to be the row |

- **Records present:** records exist only for used slots. The file the user has uses slots 0–5, and their keys are all present.
- **`0x0579` (int, between the order list and the names):** `1` on the phone and `0` on the PC. Meaning unknown; preserve it.
- **`0x0234` (string, e.g. `"Test Main"`):** unknown, not a tag; preserve it.

**Verified in the game** (each check was a save → open game → look loop with the user, on the phone):
1. **Positions:** `0x05a3`/`0x05a4` are column and row. Confirmed at the Task 8 checkpoint (layouts written by the editor matched the game's col/row); not re-checked in Task 13.
2. **Adding a tag:** the client accepts a tag in a slot that previously had no records (records added, record count raised). Checked 2026-12-03 on u10 with APK v14: a tag created in the editor appeared in the game and was still there after a game restart.
3. **Deleting a tag:** removing its records and setting its order entry to `-1` is right. Checked 2026-12-03 on u10 with APK v14: the tag deleted in the editor was gone in the game, and all other tags were intact.

**Unverified:** none of the tag writes. With all three checks passed, the `Experimental` flags are all `true`: adding a tag no longer asks for an experimental confirmation or shows the badge, and deleting is confirmed only because it is destructive. A future feature that writes a new kind of record starts behind a clear "experimental" label until it has been checked the same way.

**Note (2026-12-09):** the `Experimental` flags and the badge are gone from the code (review fix R7, finding M5). Their checked behaviour is now permanent: adding a tag never asks first, and deleting one asks only because it is destructive.

### Item data

- **Source:** the OSRS Wiki. It must include **untradeable** items, because many tag items are untradeable (Magic secateurs, Bottomless compost bucket, capes). The GE `prices.runescape.wiki` mapping lists tradeables only, so it is **not enough alone**.
- **Caching:** cache the item list (ID, name, icon file name) and downloaded icons on disk. After the first sync the app works offline; there's a manual refresh button.
- **Requests:** send a descriptive User-Agent such as `bankstander`. It must contain no personal data.
- **Unknown items:** an item ID missing from the list still shows as a placeholder with its number. It is never dropped.

### Platform

- **Toolchain on the build PC:** Rust 1.94 with the MSVC target, Visual Studio 2022 build tools, Java 17 (runtime only, not the JDK), adb. Not installed: the Android SDK, NDK, a JDK, and Rust's Android targets. Those need a one-time setup.
  - **Note (2026-12-15):** MSVC and Visual Studio are no longer used. The build PC uses Rust's GNU toolchain (`x86_64-pc-windows-gnu`) with MSYS2's MINGW64 GCC; see the README, "Desktop (Windows)".
- **Android:** eframe/winit through `android-activity` (NativeActivity or GameActivity is the builder's choice), packaged with `cargo-apk` or `xbuild`.
  - **Root** works by running `su -c ...` from Rust. Read a file with `su -c cat`, which is binary-safe through stdout. Write by putting the file in the app cache, then running `su -c` with cp, chown, chmod and restorecon.
  - **Checking the game:** `su -c pidof com.jagex.oldscape.android` (or an equivalent check per user) tells whether the game is running. If it is, saving to a game folder is refused.
- **Known risk: the soft keyboard on Android with egui.** Getting text into fields is egui's weak spot on Android. The first milestone must prove that typing in a text field works on the user's phone. If it doesn't, the fallback is a small Java/Kotlin input dialog called through JNI, used for all text entry. That is the builder's call once the problem is measured.
- **Windows:** native window and a folder picker (for example `rfd`). On Windows the app can open a `current/` folder or the official client's folder.

### Look

- The bank editor should feel like the in-game bank: dark brown frame, a grid of item icons, and the vertical tag strip on the left. It must not reuse Jagex interface art beyond the item icons fetched from the Wiki.
- Touch targets must be usable on a phone; the grid uses the full width.
- Desktop and mobile share one layout that adapts to the width.

## Approaches considered

1. **Shared web UI with thin wrappers** (HTML/JS editor; a small Kotlin WebView APK with a root bridge; the PC uses Chrome's folder access). The least code, and typing and drag and drop are solid. Rejected: the user wants Rust.
2. **Tauri 2** (Rust core plus web UI, Windows and Android). A Rust core and a web UI where typing just works. Considered and recommended at one point; the user preferred pure Rust.
3. **Rust + egui/eframe**: chosen by the user. Pure Rust, one codebase and one UI for both platforms. Trade-offs: weaker Android keyboard support (mitigated as above), and a bank look that takes more work than with CSS.

## Decided by the user

- **Local app, not a hosted page.** It must run on both the phone (APK with root) and the PC.
- **Stack:** Rust with egui.
- **Bank tags:**
  - **Like the game:** a vertical tag strip, separate from bank tabs.
  - **Tag management:** create, reorder, rename and change the icon.
  - **Grid:** drag and drop into the grid, and add new items from the Wiki item list.
- **Bank swaps:** a bank swaps panel inside the bank editor that edits the shared swap data.
- **Ground items:** the 96-name list is the user's hidden ground items, and it is editable.
- **Project order:** editor first, then the sync improvements (project 2), then the RuneLite bridge (project 3).
- **The app does all the syncing itself, and does it well.** The hard requirement: files can always be pulled, pushed and moved to the PC, even after a game update changes the formats.
- **RuneLite:** mobile and PC swaps are intentionally different, so nothing is copied between RuneLite and the mobile files automatically, now or later.

## Proposed by Claude (user may correct)

- **Location:** the app is a Cargo workspace at the root of this repo.
  - **Format crate:** a library crate (`osrs-formats`) for parsing and writing the three files, with round-trip tests against the files in `current/`.
  - **App crate:** the eframe app.
  - Project 2 can reuse the format crate in a CLI.
- **Round-trip guarantee:** the writer is tested to reproduce the three committed `preferences2` files byte for byte (u0, u10, and a PC snapshot copied in as a test fixture) before any feature writes to `preferences2.dat`.
- **Swaps view:** grouped by guessed category: bank withdraw (options starting `Withdraw-`), bank deposit (`Deposit-`), items, NPCs/objects (contains `Talk-to`, `-`-prefixed options, …). A search filters by name. Grouping is display only and never changes the file.
- **Editing one swap line:** drag options to reorder them (the first is left-click), toggle `-`, add or remove an option, delete the line, add a line.
- **Save:** saves the whole profile (the three files) at once. Each changed file is backed up first, and unchanged files are not rewritten.
- **First milestone:** a vertical slice on the phone, before building the rest:
  - It must show the APK installs, reads u0 through `su`, shows the tag strip and grid with Wiki icons, lets the user type into a search field, and drags one item.
  - It proves the riskiest parts first: Android build, root, the keyboard, touch drag.

## Settled after the builder check (Claude's calls)

- **Saving to a game folder keeps `current/` in step.**
  - **Why:** otherwise a later push from `current/` would silently put old files back over the edits.
  - **On Android:** after a successful save into a game profile folder, the same files are also written to that profile's copies in `/storage/emulated/0/Documents/bankstander/current/` (`<name>_u0.dat` / `<name>_u10.dat`), each backed up first. Backups go to that folder's `osrs_backups/<u0|u10>/`.
  - **Opening a folder (either platform):** if it is a `current/` folder, backups go to the sibling `osrs_backups/`. For any other folder, such as the official PC client's, they go to `osrs_backups/pc/` next to the app's configured sync folder; if none is configured, the app asks once.
  - **Confirmation:** the save dialog always lists every file it will write.
- **Tag item IDs.**
  - **Search:** item search shows only base items. Noted, placeholder and other variants the Wiki marks as such are hidden, and adding an item stores that base ID.
  - **Existing IDs:** IDs already in a tag are kept exactly as they are, whatever variant they are.
  - **Swaps panel:** it finds an item's swap lines by exact, case-sensitive match of the Wiki item name to the swap line's name. If no name is known, it shows "no swap data", without guessing.
- **The `-` prefix and menu identity.**
  - **Same menu means an exact match:** two lines are the same menu only if the name and the set of option strings, *including* `-`, are identical. The editor therefore never deletes a line because it differs from another only by `-`.
  - **Duplicates from toggling:** if toggling `-` makes a line an exact copy of another, the copies are merged on save. That's the one kind of duplicate known to be safe to remove.

## Left to the builder

- **Libraries and app shape:** crate choices (HTTP, image decoding, caching), the APK packaging tool, NativeActivity versus GameActivity, and the app's internal state model.
- **Item list source:** which OSRS Wiki endpoint provides the full item list including untradeables, and how it is paged.
- **Look details:** exact colours, sizes and spacing for the bank look.
- **Undo:** whether to add undo/redo. Nice to have, not required.
