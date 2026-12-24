# Bankstander

Edit Old School RuneScape's own settings files from your phone: menu entry swaps,
shift-click swaps, bank tags and hidden ground items, for every Jagex account on the phone.
The phone app is the main one (Android, with root: the game keeps these files in its
private folder). A desktop app does the same for the PC client on Windows, Linux and macOS.

<table>
  <tr>
    <td><img src="docs/screenshots/accounts.png" width="260" alt="Accounts: the accounts on the phone, one open for editing with one unsaved change"></td>
    <td><img src="docs/screenshots/swaps.png" width="260" alt="Swaps: every menu entry swap of the open account, searchable, with its left-click option first"></td>
    <td><img src="docs/screenshots/swap-editor.png" width="260" alt="A swap open: the Banker's options in the order the game shows them, to drag, hide or remove"></td>
  </tr>
  <tr>
    <td align="center">Accounts</td>
    <td align="center">Swaps</td>
    <td align="center">Reordering a swap</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/bank.png" width="260" alt="Bank: a bank tag's tabs down the side and its layout as a grid"></td>
    <td><img src="docs/screenshots/ground.png" width="260" alt="Ground: the hidden ground items, searchable"></td>
    <td><img src="docs/screenshots/settings.png" width="260" alt="Settings: font, interface size and item labels"></td>
  </tr>
  <tr>
    <td align="center">Bank tags and layouts</td>
    <td align="center">Hidden ground items</td>
    <td align="center">Settings</td>
  </tr>
</table>

What it does:

- **Swaps**: reorder, hide or add the options of any item, NPC or object menu (the first
  is the left-click), and the shift-click option of items.
- **Bank**: bank tags with their tab icons, and each tag's layout as the bank shows it;
  drag items around, add or remove them, and set an item's bank swaps.
- **Ground**: the list of hidden ground items.
- **Accounts**: every account on the phone (or the PC), with an unsaved change shown as
  such; copy one account's settings to others.
- **Safe saves**: nothing is written until Save, and every save backs up the files it
  overwrites first (keep them all, or the last N, at least 5). An edit not saved yet
  survives closing the app as a draft.

The pictures are drawn by the app itself, headless, on the test fixtures (see "Settings" below).

Bankstander is a fan-made tool. It is not affiliated with or endorsed by Jagex; Old School
RuneScape is a trademark of Jagex Ltd.

Licence: GPL-3.0-only (see `LICENSE`), copyright © 2026 Extreme-Hunt. You may use, change
and share it; what you share that is built on it must stay GPL-3.0 with its source. The
fonts, the code derived from RuneLite and the crates keep their own licences (see
"Third-party notes").

The sync folder (`bankstander`) holds one folder per account, `osrs_backups/<place>-<id>/`
and a hidden snapshot `current/<place>-<id>/` (see `sync-folder.md`).

Crates:

- `osrs-formats`: readers/writers for `preferences2.dat`, `entryswaps*.dat`.
- `osrs-sync`: file layout, save, copy settings, backups and restore, remove and delete,
  root (`su`) file access on Android.
- `osrs-items`: OSRS Wiki item list, and item icons from RuneLite.
- `osrs-js5`: reads the game's JS5 cache from OpenRS2 (containers, reference tables).
- `osrs-menus`: the game menus (item, NPC and object options) built from that cache.
- `osrs-fonts`: the RuneScape fonts built from that cache, as TTFs.
- `bankstander`: the egui app (the desktop binary, and the library the phone app runs).
- `bankstander-android`: the Android native library (`cdylib`) and the APK's settings;
  empty on other targets, so desktop builds never link the app as a DLL.

The icon is in `crates/bankstander/assets/icon/` (`bankstander.ico`, which `build.rs`
links into the Windows exe with MinGW's `windres`; `window.png` for the window and its
taskbar button; the SVG) and `crates/bankstander-android/res/` (the launcher's adaptive
icon, with a one-colour layer for themed icons). `docs/icon/` shows where it came from.

## Desktop

To install without building: the [releases](https://github.com/Extreme-Hunt/bankstander/releases)
have a Windows installer (`.msi`, for you only, no admin rights) and a portable `.zip`, a
Linux AppImage and `.tar.gz`, and a macOS `.dmg` (see "Packages and releases" below).

Build with rustup's `cargo`: `rust-toolchain.toml` pins Rust 1.100.1 (bump it on
purpose; rustup installs it on first use, with the Android target the file names).
The same commands build, test and run on every desktop OS:

```sh
cargo test --workspace     # about a minute warm
cargo run -p bankstander   # starts on the Accounts screen
cargo run -p bankstander -- <folder>   # or open a folder of game files
```

Windows is the OS the app is used and tested on. CI builds, lints and tests it on Linux
and macOS too (GitHub's runners, headless); it has not been run on a real Linux desktop or
Mac yet.

### Windows

The build uses the GNU toolchain with MSYS2's MINGW64 GCC as the
linker and C compiler; no Visual Studio or MSVC Build Tools are needed.

One-time setup (the first two steps once per PC, the rest per user):

1. Install [MSYS2](https://www.msys2.org/) to `C:\msys64` and update it (`pacman -Syu`,
   as often as it asks).
2. In the MSYS2 shell: `pacman -S mingw-w64-x86_64-gcc`. It brings `libgcc`, which
   Rust's GNU target links (llvm-mingw's `gcc.exe` is a clang wrapper without it, so
   never let that one link).
3. Make rustup resolve the pinned version to the GNU host, and install it:

   ```sh
   rustup set default-host x86_64-pc-windows-gnu
   rustup toolchain install 1.100.1 -t aarch64-linux-android -c clippy -c rustfmt
   ```

4. Name the linker by its full path in the user-level `%USERPROFILE%\.cargo\config.toml`
   (not in the repo: the path is this PC's), so no `gcc.exe` elsewhere on PATH is used:

   ```toml
   [target.x86_64-pc-windows-gnu]
   linker = "C:/msys64/mingw64/bin/gcc.exe"
   ```

C code in the dependencies (`ring`) is compiled by the `gcc.exe` found on PATH, and
GCC's own programs load their DLLs from PATH, so `C:\msys64\mingw64\bin` must be on
PATH ahead of any other `gcc.exe` (llvm-mingw's, on this PC's user PATH, comes later:
the machine PATH is searched first). PowerShell and cmd then work as they are.
Git Bash puts its own `/mingw64/bin` first, whose older DLLs break GCC's `cc1.exe` (it
exits without a message, and cc-rs reports "Compiler family detection failed"), so in
Git Bash put MSYS2's first, per shell or in `~/.bashrc`. On this PC `~/.bashrc` already
does so (and adds cargo to PATH in MSYS2's own shells, which use the Windows home
through `db_home: windows`):

```sh
export PATH="/c/msys64/mingw64/bin:$PATH"
```

`rustup show active-toolchain` should then say `1.100.1-x86_64-pc-windows-gnu`. The
release exe links the MinGW-w64 runtime and libgcc statically: it imports only Windows
system DLLs (`objdump -p target/release/bankstander.exe | grep "DLL Name"`).

### Linux

1. Install rustup (https://rustup.rs) and a C compiler (the `ring` crate compiles C):
   on Debian or Ubuntu `sudo apt install build-essential`, on Fedora
   `sudo dnf install gcc`.
2. `cargo run -p bankstander` from the repo root.

At run time the app needs a Vulkan or OpenGL driver (wgpu draws the window), an X11 or
Wayland session (libX11 / libxkbcommon or libwayland-client are loaded when the app
starts) and, for the folder pickers, the desktop's file chooser portal
(xdg-desktop-portal, standard on GNOME and KDE), else `zenity`. The official client runs
under Wine or Proton on Linux; see "Where the app finds the game".

### macOS

1. Install the Xcode Command Line Tools (`xcode-select --install`: the linker and a C
   compiler) and rustup (https://rustup.rs).
2. `cargo run -p bankstander` from the repo root.

Where the official macOS client keeps its accounts is not confirmed; if Auto finds no
game folder, choose it under Settings › Game folder.

### The gate

`scripts/check.sh` is the gate, locally and in CI (`.github/workflows/ci.yml` runs
`--strict` on Linux, with the Android NDK, cargo-apk and cargo-deny, and clippy and the
tests on Windows, with the GNU host, and on macOS, for every push to `main` and every pull
request). It runs its own
test first (`scripts/test-check.sh`: which steps run and what the summary says, with a
stand-in cargo), then clippy (warnings are errors), the tests, the root-script tests (with
`--strict` or `--full`, or when the staged change touches `rootfs.rs` or `rootshell.rs`;
they need a POSIX sh, `sh` or `dash`, which Git Bash has), `cargo deny check` and
`cargo apk check` (the Android env comes from `scripts/android-env.sh`, see "Build"). A
check it can't run (no POSIX sh, cargo-deny not installed, no NDK) or doesn't run (the
root-script tests with nothing of theirs staged) is skipped and named in the summary at
the end ("Checks passed (skipped: …)"); only "All checks passed." means every check ran.

- `--quick`: clippy and the tests, plus the root-script tests when the staged change
  touches `rootfs.rs` or `rootshell.rs` (the pre-commit hook); no cargo deny or cargo apk
  check. Its summary names what it did not run.
- `--strict`: the root-script tests always run (about 3 minutes more), and a skipped check
  fails the run. **Run `scripts/check.sh --strict` before each fast-forward of `main` and
  each APK build** (`scripts/build-apk.sh` runs it itself).
- `--full`: the root-script tests run whatever is staged (with no POSIX sh they are
  skipped, and the summary says so, not failed), without failing on other skipped checks.

`scripts/install-hooks.sh` turns on the pre-commit hook: it sets `core.hooksPath` to the
tracked `scripts/hooks`, for the main checkout and every worktree, and the hook runs
`scripts/check.sh --quick`. Each ignored test says in its `#[ignore = "…"]` why it is left
out of the usual run: the root-script tests under bash (the phone's own shell is not), the
benchmarks, a check against a real file, the screenshot tests (see "Settings" below), the
dump of the root scripts for the device checklist (`dump_root_scripts`, into
`target/root-scripts/`), and two that download from archive.openrs2.org:

```sh
scripts/check.sh --strict
cargo test -p osrs-sync -- --ignored sh_            # needs a POSIX sh (Git Bash) and /tmp, and a GNU-style stat (not macOS's)
cargo test --release -p bankstander bench_ -- --ignored --nocapture
OSRS_PREFS_CHECK=<a real preferences2.dat> cargo test -p osrs-formats -- --ignored local_file
cargo test -p osrs-fonts -p osrs-menus -- --ignored live_   # downloads from archive.openrs2.org
cargo test -p osrs-sync -- --ignored dump_root_scripts      # writes target/root-scripts/*.sh
```

### Packages and releases

The scripts in `packaging/` build the release and package it, each on its own OS, into
`dist/release/`:

| OS | Script | Packages |
|---|---|---|
| Windows x64 | `pwsh packaging/windows/package.ps1` (needs WiX 5: `dotnet tool install --global wix --version 5.0.2`) | `bankstander-<version>-windows-x64.msi`: installs for the current user only (no admin rights) into `%LOCALAPPDATA%\Programs\Bankstander`, with a Start menu shortcut and an entry in Apps; a newer one, or a rebuild of the same version, replaces it. `…-windows-x64-portable.zip`: the exe, to run from anywhere |
| Linux | `packaging/linux/package.sh` (downloads appimagetool once, pinned by SHA-256) | `bankstander-<version>-linux-<arch>.AppImage` (one file: `chmod +x` and run) and `.tar.gz` (`bin/` and `share/`: `tar -xzf <file> -C ~/.local --strip-components=1`) |
| macOS | `packaging/macos/package.sh` | `bankstander-<version>-macos-universal.dmg`: Apple silicon and Intel, ad hoc signed only, so macOS asks once (System Settings → Privacy & Security → Open Anyway) |

`.github/workflows/release.yml` runs all three on GitHub's runners (Linux on Ubuntu 22.04,
so the binary runs on any distro with glibc 2.35 or newer). To release: bump `version` in
`Cargo.toml`, then push that commit to the `release` branch
(`git push origin main:release`); the workflow makes a draft release `v<version>` with the
packages and `SHA256SUMS.txt`. Attach the APK, which only the build PC can sign:
copy `dist/bankstander-<version>-<commit>.apk` to `bankstander-<version>-android-arm64.apk`,
add its line to `SHA256SUMS.txt` (`gh release download v<version> -p SHA256SUMS.txt`, then
`sha256sum <apk> >> SHA256SUMS.txt`) and upload both
(`gh release upload v<version> <apk> SHA256SUMS.txt --clobber`; `scripts/build-apk.sh`
compiles the home folder's path in as `~`, so the APK doesn't name the PC's user). Then
publish the draft (`gh release edit v<version> --draft=false --latest`). A pull request that changes `packaging/` or the workflow runs it as a dry run for Windows and
Linux (the packages are kept as the run's artifacts; GitHub's macOS runners are often too
busy for every pull request; after changing `packaging/macos/`, start the workflow by hand on the
branch: `gh workflow run release.yml --ref <branch>`).

## Using the app

### How editing works

- **Open an account.** The app starts on **Accounts**: one card per account (on the phone
  the Personal and the Work profile, on the PC the PC client). Tap a card to open that
  account's game files. The app opens the account you edited last, and the bar at the top
  of every screen says which account is open and how many changes it has.
  A session that is not the game's own files says so on that bar, in amber: an account's
  snapshot in `current/` (opened with Open folder…, or from a draft) reads "Copy 17 Dec
  12:58" (when its files were last written) over "Test Main · Personal · not the live
  game", and its card says "copy open"; another folder reads its name ("mine/") over
  "Folder · not the live game". Where that can't be read whole beside Undo (a phone),
  the chip has a full-width row of its own under the bar's buttons (still too narrow:
  the account goes first, then the profile). The bar's menu then starts with **Back to
  the live game**,
  which opens the account itself (a folder that is no account's closes), asking first
  about unsaved changes.
- **Edit.** **Swaps**, **Bank** and **Ground items** edit the open account. **Undo** (the
  bar's button, or Ctrl+Z; Ctrl+Shift+Z redoes) takes back an edit. On a touch screen,
  with a hold above 0 (Settings › Display), scrolling never moves anything: hold an item
  still for a moment to drag it.
- **Bank: 10 rows.** The game shows a bank tag's layout only in its first 10 rows of 8
  (an item further down breaks the tag's scrolling in the game), so the Bank grid has
  exactly 10 rows: moves, drops and added items land only there, and a full tag refuses
  another item ("This tag is full: the game shows 10 rows of 8. Remove an item first.").
  The grid's hint says what to do in the platform's words, at body size: on the phone
  "Tap: bank swaps. Hold and move: drag. Hold: more.", on the desktop "Click an item for
  its bank swaps; right-click a tag or item for more." (every hint says Tap and hold on
  the phone, Click and right-click on the desktop).
  The count over the grid reads "49 / 80" (cells used, of the game's 80); the add dialog's
  title says how many are free ("Add items to farming · 31 free"), and on a full tag it says
  so before anything is typed. Add items marks (✓) the items the tag already has, on the
  phone as on the desktop; a tap on one adds another copy. A tap on an empty cell adds
  there: while the tag has a free cell a line under the grid's hint says so ("Tap an empty
  cell to add an item there.", on the desktop "Click an empty cell to add an item
  there."), and the cell shows a gold "+" when hovered or pressed. The add dialog opens
  titled by the cell ("Add to row 4, col 6 of farming · 31 free"; on a wide window the inspector's search takes the focus,
  the cell named under it), the first item picked lands in that cell and the next ones in
  the free cells after it, row by row. An added or duplicated item is scrolled into view.
  **+ Add items…** still adds at the first free cell. The refusal is a warning (on a
  wide window, under the inspector's search field) and goes when another tag is opened or
  the search changes.
  A tag that already has items below row 10 says so above the grid ("2 items are below
  row 10, where the game can't show them.") and lists them under it, where they can be
  dragged up, removed or duplicated; **Move them up** puts them into the first free cells
  (one edit, one Undo), and says how many still don't fit when the tag is too full. A
  listed item dragged onto an item of a full tag swaps with it, and the toast says that
  item is now below row 10. Copy and Save never move items by themselves. Held near the
  top or bottom edge of the grid (or of the tag strip), a dragged item (or tag) scrolls
  it, faster nearer the edge, so any item reaches any of the 10 rows in one move.
  On a touch screen the dragged item is drawn just above the finger, so the cell it drops
  in (under the finger, outlined) stays in sight. The tag strip's slots are the grid's
  cells (at least 40 pt on the phone, each still a 48 pt tap target there), so the strip
  takes no more width than it needs and the grid gets the rest.
- **Bank on the desktop.** The cells are sized so all 10 rows fit the window's height
  under the tag's header (down to 40 pt cells; a lower window scrolls the grid), and the
  tag strip's slots shrink with them, so more tags show. On a wide window the inspector
  (**Add items** and **Bank swaps**) sits right beside the grid instead of at the
  window's edge, and the tags, grid and inspector are centred in the window.
- **Empty panes.** On a wide window, Swaps with no line open says "Pick a line, or start
  a new one." with its own **+ New swap…**; Accounts with no account open says "No account
  open." and how to open one ("Click an account to edit it." on the desktop).
- **Swaps on the phone.** Upright (Compact), each line is one row, a tap high: its name
  (and where it applies), and under it its options in the game's order, the left-click
  in gold (one per menu on a mixed bank line), the rest muted, hidden ones struck through.
  Tap a row to open the line's editor, where the options are reordered, hidden and
  removed; hold it for the line's menu. Wider (Medium) each line stays a card of option
  chips, and at Expanded one dense row.
- **Swaps: nothing found.** A search with no results says so (`No lines match "zzzz".`,
  naming the filter in use too) and offers **Clear search** (**Show all** when only a
  filter is on) and **+ New swap for "zzzz"…**, which opens New swap with that name. A
  file with no lines reads "No swaps yet." with **+ New swap…**. The buttons that open the
  add dialog end in "…" (**+ New swap…**, **+ Add items…**, **+ Hide items…**); **+ New
  swap for "zzzz"** opens the form at once, so has none. New swap's dialog closes on the
  name tapped, so its button is **Cancel** (Bank's and Ground items' stay open over one
  add after another and end with **Done**).
- **New swap: why Add swap is off.** A name with a comma (the file's separator) says `A
  name can't contain ",".`; a second withdraw (or deposit) line for a name says "Ranarr
  weed already has a deposit swap:" with **edit it**, which opens that line in place of
  the form.
- **Names the game doesn't know.** With the game menus built (Settings), New swap warns
  under a name that is no item, NPC or object ("Not a known item, NPC or object: check
  the spelling."); Add swap stays available. Without the menus nothing is flagged, as
  NPC and object names can't be checked then.
- **Ground items: exact or containing.** The game hides a ground item by its name, in any
  case, with `*` for any text. **+ Hide items…** lists the matching items first, then
  `Hide exactly "ranarr"` (the typed name itself, unless an item has it; flagged as above
  when the game doesn't know it) and `Hide all containing "ranarr" (*ranarr*)`, which hides
  every name with "ranarr" in it. Typed text with a `*` is one row, `Hide "Rune *"`. A name
  already hidden in another case is marked ✓ and isn't added again.
  The list reads A–Z, down each column on a wide window (the file keeps its own order). A
  name just added is scrolled into view and highlighted for a moment; a search that would
  hide it is cleared.
- **Shift-click swaps: none yet.** The game makes `entryswapsalt.dat` with the first
  Shift-click swap, so an account may have none. Its **Shift-click swaps** tab then offers
  **Start Shift-click swaps**, which opens New swap; Save creates the file once it has a
  line (until then there is nothing to save). This needs the account's `entryswaps.dat`
  in the version the app knows, whose format the new file takes; without it the tab says
  to set a Shift-click swap in the game first.
- **Swaps: mixed bank lines.** A line holding both deposit and withdraw options (e.g.
  `Bird nest,Deposit-All,Deposit-1,Withdraw-14,Withdraw-All`) orders both bank menus: it
  reads "Bank · Deposit + Withdraw", shows under both the Deposit and the Withdraw filter,
  marks the left-click of each menu (the first shown option of each), and its editor
  lists the options under "Deposit" and "Withdraw". The file is never rewritten for it.
- **Swaps: ✕ in a line's editor.** ✕ takes an option out of the line, so it keeps the
  game's order, after the listed ones: the toast says so (`"Drop" back to the game's
  order`, with Undo), and the option is offered again under "Not listed (game's order)".
  Taking out a line's only option deletes the line.
- **Save.** Save writes the changed files into the game's own folder. It first backs up
  all of the account's game files (a snapshot, see Backups… below), in
  `osrs_backups/<place>-<id>/`, and says so in a toast with **Restore…** (which asks, then
  puts back the files the save wrote).
  It refuses while the game runs ("Not saved: the game is running", with **Retry**, and on
  the phone **Force close game…**, which asks first), because
  the game would overwrite the files when it exits. Ctrl+S on the desktop. Save also keeps
  the account's snapshot in `current/<place>-<id>/` in step. The app's own snapshot is
  never backed up, but changes saved into it (that folder opened with Open folder…) are: a
  Save there backs up what it overwrites, and whenever the app brings the snapshot in
  line (a Copy's refresh, a Save or Restore to the game) it first backs up a file that
  differs from what the last sync left there (`synced.txt`; one that is damaged is moved
  aside once as `synced.txt.damaged` and a new record started). Such a backup shows in the
  account's Backups list like any other set, as a set of just those files; restoring it
  puts your saved changes into the game.
- **When the game changed the files meanwhile.** On return to the app, files you haven't
  edited are read again quietly. If you edited a file the game also changed, Save asks:
  **Keep my changes** keeps yours and the game's other changes (it asks about a tag, list or
  line only when both sides changed that very one), **Use the game's** drops your changes to
  that file. A backup is made first.
- **Files in a newer version.** A game update can write a file in a version this build
  doesn't know. Such a file opens read only, and the app asks ("Unknown file version",
  naming the file and both versions) once per run, each run until you choose Continue:
  **Continue** makes every account's file of that kind in that version editable, now and
  in later runs (kept in `settings.txt`, see below); **Not now** leaves it read
  only until you choose **Edit anyway…** (on the screen's read-only strip, or on the toast
  an edit shows), which asks again.
  While the open account has a read-only file, Save never writes it, and Copy settings
  and Restore on that account are refused.
- **Unsaved changes.** Tap "• N changes" on the bar for the changes sheet ("3 unsaved
  changes"): one line per area naming what changed ("Bank tags: 2 changes (farming,
  pvm)", "Swaps: 1 change (Bird nest)"; the tags, swap lines or ground items that differ
  from the files as read, at most five, then "…"). A line takes you to its screen
  (Shift-click swaps to that file on Swaps). **Save** saves, as the bar's Save does;
  **Discard** drops every unsaved change at once (the sheet is the confirmation).
  Every question about unsaved changes (opening another account, closing, a copy, a
  restore, a draft) names them by these areas; the file names are folded under "Files".
- **Drafts.** Unsaved changes are kept as a draft in the app's private storage (every 30 s
  while there are some, and when the app closes or goes to the background). At the next
  start the app offers them back on the same account. If the game changed a file since,
  Restore merges the draft's changes with the game's newer version as Keep my changes does,
  and asks only where both changed the same tag or menu (drafts from before this
  version go back whole, and the question says so). Save and Discard remove the draft.
  A drafted file that can't go back yet (read only, or in a version not accepted) stays
  in the draft until it goes in; your own changes to that file meanwhile are not drafted
  (a message says so once): Save keeps them.
- **Layout.** One app, three sizes: **Compact** (a phone upright: the screens are in a
  bottom navigation), **Medium** (tabs along the top) and **Expanded** (a desktop window or
  a tablet: the lists and their editors sit side by side). Settings is the gear, the last tab. The
  desktop window opens at 1280×800 (Expanded), smaller where the monitor hasn't room,
  and after that keeps the size you give it.
- **Desktop keys.** Ctrl+S saves, Ctrl+1 to Ctrl+4 pick a screen, Ctrl+, shows
  Settings, Ctrl+F searches, Ctrl+Z undoes and Ctrl+Shift+Z redoes, Ctrl+= / Ctrl+- /
  Ctrl+0 make the interface bigger, smaller or 100 %, Escape closes the innermost open
  thing, and Shift+F10 opens the focused thing's menu (⌘ for Ctrl on macOS). Save, Undo,
  the screen tabs (the gear too) name their key when hovered. In **Swaps** at Expanded, ↓
  and ↑ move through the lines, Enter opens the selected line and Delete deletes it
  (with Undo). In the **Bank**, with an item selected, the arrow keys select the next
  item that way, Alt+arrow moves it one cell and Delete removes it (with Undo). Tab
  moves the focus, shown by a light ring a little outside the control; a screen reader
  is told of each message as it shows.

### Accounts

A card's menu (the three dots) is headed by the account's name (the bar's account menu
by the open session's), not "Choose Option" as a game object's is; its entries that open
a dialog end in "…", as the same buttons beside the cards do on a wide window. A card says
which game files are missing, but not `entryswapsalt.dat`: an account without Shift-click
swaps has none. On the phone without root, only **Check again** is offered (no
**Refresh**). With no account open the bar's chip has no arrow: it goes to Accounts.
Whatever is refused because the game runs says so one way, in its toast and in Results:
"Not saved: the game is running" ("Not copied", "Not backed up", "Not restored", "Not
deleted"), on the phone with **Force close game…**, and **Retry** for a save.

- **Copy settings to accounts…**: copies the files you tick (**Swaps**,
  **Shift-click swaps**, and **Bank tags, ground items and client settings**; all three at
  first) over those of the accounts you tick (none at first; until one is, Next is off and
  "Tick at least one account." says so). Its confirm folds the files under "Files", by
  account: each account's name, then what it gets ("Swaps (entryswaps.dat)"). It refreshes the source's snapshot from its
  game files first, backs up the game files it replaces, refuses while the game runs, and warns before
  replacing a game file that changed since the last copy (each Save, Restore and Copy records, per
  account, a hash of every file in `current/<place>-<id>/synced.txt`). If the account it
  copies from is open with unsaved changes, it offers "Save and copy" or "Copy without them"
  (the changes stay open, unsaved); if a ticked account is open with unsaved changes, it asks "Save
  first" or "Discard" before copying over them.
- **Back up now**: backs up the account's game files as they are, straight from the game,
  as one set; a toast says "Backed up (N files)". When the newest set already holds the
  same files with the same bytes it makes none and says "Already backed up (same as
  17 Dec 21:40)", so tapping it while nothing changed never pushes older backups out under Keep
  backups; when Keep backups deletes older ones, the toast adds "; N older backups
  removed". It refuses while the game runs. It is also at the top of the Backups list,
  which stays open: "Backing up…" beside the button while it runs, then the new set at
  the top and the outcome under the button (no toast; on the phone with **Force close game…**
  under it when the game runs). An account's card says when its newest backup was made
  ("Last backup 17 Dec 21:40").
- **Backups…**: the account's backup sets, newest first. Each set is a snapshot: before
  Save, Copy settings or Restore writes to the game, every game file the account has
  (`preferences2.dat`, `entryswaps.dat`, `entryswapsalt.dat`; one it lacks is left out) is
  backed up together, unless the newest set already holds exactly those files with the
  same bytes. Older sets may hold fewer files; they show just those, with their sizes.
  Each row says when the set was made and, on its first line, what made it ("17 Dec 12:58
  · Before Save", "· Back up now", "· Before Copy from Test Alt · Work" ("from this
  account" for the account's own copies, backed up when a copy from it starts), "·
  Before restore of 17 Dec 12:58"; a set of an earlier build says only its time); then
  its files, each that holds exactly what the game has now marked "· same as now" (the
  newest 20 sets are compared, and a backup file is read only when its size is the game
  file's, so opening the list stays a few reads on the phone). The list closes with
  **Close**. A row's **Restore…** shows its files, all ticked: **Restore** puts back only the ticked ones (the current game
  files are snapshotted first, so a restore can itself be restored), and refuses while the
  game runs. Each set is one folder in `osrs_backups/<place>-<id>/`, named for the second
  it was made in UTC, `YYYY-MM-DD_HH-MM-SSZ` (e.g. `2026-10-25_01-30-00Z/`; a second set in
  the same second gets `_2`, then `_3`), so the hour that comes twice when clocks go back
  keeps them in order. Its files keep the game's own names (`preferences2.dat`,
  `entryswaps.dat`, `entryswapsalt.dat`). A set is written into a hidden folder
  (`.<name>.osrs-tmp`), marked complete (an empty `.complete` in it, which is no backup
  file) and renamed in one step, so it is there whole or not at all; one left by a crash
  is never listed; a later backup of that account finishes it (renames it to its set's
  name) when it is marked complete, and removes it when it is not. In the same step the
  set records what made it, in another empty file, `.origin-<what>` (`save`,
  `back-up-now`, `copy-from-<place>-<id>`, or `restore-<time of the restored set>`); a
  set made by an earlier build has none.
  Only folders named in that form are listed (and counted by Keep backups); anything else
  there is left alone, including the single-file backups of earlier builds
  (`entryswaps_20261025_013000Z.dat`): the app no longer reads them. To list one again,
  move it into a folder named for its time and rename it to the game's name:
  `entryswaps_20261025_013000Z.dat` becomes `2026-10-25_01-30-00Z/entryswaps.dat`
  (files of one time go into one folder). Times are shown in local time, in one short
  form everywhere (backups, drafts, copies, Results): "17 Dec 12:58", with the year when
  it isn't this year's ("17 Dec 2025 12:58"); the Backups list adds the seconds only to
  sets that share a minute, and Results always shows them.
- **Remove from list**: hides the account (listed in the backups folder's
  `settings.txt`); **Bring back** under "Removed accounts" undoes it. Nothing is
  deleted. Under "Custom" backups, bringing back an account that has more backups than that
  number first asks before its oldest backups are deleted.
- **Delete…**: deletes the account's game folder on this device, its snapshot and its
  backups, after listing exactly those folders and a tick. In the backups folder only the
  app's own folders go (each set's, and a set's leftover hidden folder); from a set's
  folder only its game files, `.complete` and `.origin-…` go, so a file you put there (an old
  single-file backup not renamed yet) stays, with its folder; anything else in it (a
  folder of old single-file backups, say) is kept, and the folder itself goes only
  when nothing else is left. Its line says both ("30 backups, … . 2 other files and
  folders are kept."), and so do the Results.

#### Copy your phone's settings to the PC

On the desktop, the phone's accounts (their copies in `current/u0-<id>/` and
`current/u10-<id>/`, synced from the phone) have cards saying "Not found in the game on this
device". Their menu has **Copy settings to accounts…** too: it copies the phone's copy to the
PC client's accounts you tick, the PC entry of the same game account included (same id,
`pc-<id>`). The dialog says where the files come from and how fresh ("From the phone's
copy, last synced 17 Dec 21:40": the newest time the copy's files were written, which
a sync tool such as Syncthing keeps), and ticks only the files the copy has. Everything else
is as any Copy settings: each PC account is backed up whole first, keeps its own account
name, never gets a file in another version than its own, and the game must be closed. The
phone's copy and its `synced.txt` are never changed by it (it is copied as it is, not
refreshed: sync the phone first for its newest settings). On the phone it works the same
way the other way round: a PC account's copy goes to the phone's accounts.

### Settings

- **Game folder** (desktop): where the PC client keeps its accounts, the
  `Old School Runescape` folder holding `users/<id>/`. **Auto** (the default) uses the
  first folder it finds (see "Where the app finds the game") and says which, or "Auto:
  no game folder found"; others it found are named under it. **Choose game folder…** picks
  one instead: the client's folder, its `users/` folder or an account folder in it, or
  the folder holding `Jagex/`. It must hold an account folder with a game file (log in
  once with the client first), else it is refused with why and nothing changes. The
  choice is kept in `settings.txt` as `pc.game_folder.<os>` (`windows`, `linux`,
  `macos`), so PCs of different kinds sharing a backups folder each keep their own. A
  chosen folder that is gone or no longer holds an account is said in red and is not
  replaced by Auto's: the PC accounts are not listed until you choose again or **Use
  Auto**. Each account read with names (start, Refresh) looks for the folder again, in
  its job, off the UI thread. When the settings file says another folder than the one
  in use (another run on the same OS chose one, or the line is gone: Auto), Results
  says so and the accounts are read again with it. Choosing a Wine prefix, its
  `drive_c` or a Windows user's folder in it finds the client inside.
- **Backups folder** and **Open folder…** (desktop): where the backups live, and an
  advanced way to edit any folder holding files with the game's names (its backups go to
  `osrs_backups/<folder name>/` of the backups folder). A PC client account's own folder
  (`users/<id>` of the client) opens as that account: its Save takes the account's
  snapshot and keeps `current/pc-<id>/` in step, as from its card. A folder given on the
  command line opens once the game folder has been looked for, so this holds for it too.
  Any folder shaped like an account's (`users/<id>`) is saved only with the game closed,
  whether or not it is the client in use. A folder in `osrs_backups/` (a backup set) is
  never opened, as a Save would write over that backup: "This is a backup folder. Use
  Backups › Restore to bring a backup back." Any other opened folder is named on the
  session bar by its own name, as not the live game (see Accounts above).
- **Display**: **Font** (RuneScape, the default, or Noto Sans for every text; until the
  RuneScape fonts are built Noto Sans is used either way; where the pixel font can't be
  crisp at the size in use, a note names the sizes at which it is, or says that at your
  display scaling, such as Windows' 125 % or 150 %, it is crisp at none), **Interface size** (the steps
  of 100/110/125/150/200 % that leave the screen at least 320 pt wide and 270 pt tall: on
  the phone of its shorter side, the same steps either way up (a 360 or 384 dp phone
  100/110 %, a 412 dp phone up to 125 %, a tablet more); on the desktop of the monitor's
  size, so all five on a usual monitor, also Ctrl+= / Ctrl+- / Ctrl+0; with only 100 %
  room a note says so; on the phone default 100 %; a size the screen has no room for now
  is shown at the largest step offered under it and kept for later), **Item labels** (herb
  labels on item slots and their length), and **Bank: / Swaps: hold before dragging (ms)**
  (touch screens): how long a touch is held still before it drags instead of scrolling,
  0 to 1000 ms (default 250; 0 drags at once). On the desktop, until a size is picked,
  the default comes from the monitor's width in points at the system's scale (its pixels
  over Windows' scale, never over the app's own size): 2200 pt or more starts at 125 %,
  else 100 %. Without a monitor size the window's width is used. The default is decided
  once at start; resizing never changes it.
- **Item list, fonts and menus**: a row each, with its status and its own button:
  **Refresh** the item list (OSRS Wiki), the fonts (the RuneScape fonts) or the menus (the
  game menus, from the newest OpenRS2 cache; the button reads **Update** when a newer cache
  is out, offered on a line under the row, and **Build** while the menus were never built).
  The menus load at start-up and are
  checked against OpenRS2 at most once a week, as the game updates weekly (asking whether
  its cache list changed, when the server says how; OpenRS2 does not yet, so the ~1.4 MB
  list is fetched); **Refresh** or **Update** works any time. A newer cache is never
  downloaded unasked. The newest complete cache is used.
- At start, while the RuneScape fonts aren't built and the offer was never answered, a
  toast offers to build the fonts and game menus (about 3 MB download): **Build** or
  **Not now**; either answer is kept.
- **Keep backups**: "Forever" (the default: no backup is ever deleted) or "Custom", a
  number of backups to keep (5 or more, digits only), kept in the backups folder's
  `settings.txt` so the phone and the PC share it. The number counts backups per account,
  a backup being a set (the files one Save, Copy settings, Restore or Back up now backed
  up together, of whatever kinds): a set is kept or deleted whole, never split. The newest
  backup of each file (preferences2, entryswaps, entryswapsalt) is always kept too, so a
  run of saves of one file never deletes the last backup of another. Choosing a
  smaller number lists what it would delete (per account how many backups, from which
  date) and deletes only that after "Delete old backups". After that, Save, Copy
  settings, Restore and Back up now delete the oldest sets beyond that number of the
  accounts they backed up; never a set holding a backup the run made, nor the set a
  restore came from (also the files you left unticked), never a removed account's, and
  none of an account whose fresh set is named older than the ones kept (a clock set
  back). A backup that can't be deleted is a failed line in Results, but the run itself
  still succeeded: its message says so too ("…; some old backups could not be deleted"),
  with **Details**.
- **Results** (last, closed at first; a message's **Details** opens it, as does a finished
  run that has no message of its own): **Copy log**, and the last runs, with every line of
  what they did. While it holds failures not yet seen open, its header counts them
  ("Results · 1 failed").
- **Licences**: the third-party notices (see below) and where the item data comes from,
  beside the build label.

UI tests drive the real screens headless with `egui_kittest` (synthetic input in the
app's own event queue, on the `osrs-formats` test fixtures; no test reads the repo's
`current/`). Review screenshots are rendered with wgpu by the ignored `*screenshots`
tests, all run by one filter: `cargo test -p bankstander screenshots -- --ignored`. They
write `*.png` into `.superpowers/shots/<group>/` (made if missing; two of them need the
cached item list). The shots in the RuneScape fonts are left out of that filter: they
need `BANKSTANDER_FONTS` set to a scratch folder outside the repo, and build the fonts
there from archive.openrs2.org when it has none (with it set, the other shots use those
fonts too):

```sh
BANKSTANDER_FONTS=<folder> cargo test -p bankstander font_shots_needs_env -- --ignored
```

The README's pictures (`docs/screenshots/`) come from their own ignored test, drawn as on
the phone with the item icons the app has cached (open it once first) and in Noto: only
the PNGs are committed, never the icons or the RuneScape fonts:
`cargo test -p bankstander readme_shots -- --ignored`, with `BANKSTANDER_FONTS` unset.

The root `.gitignore` ignores `.superpowers/`: the PNGs show game art, so they are never
committed.

### Where the app finds the game

The PC client keeps one folder per account, `users/<id>/`, in its folder
`Jagex/Old School Runescape` (the letter case is not relied on). Settings › Game folder
"Auto" looks for it here, the first found is used, and only a folder holding `users/`
counts:

- **Windows**: `%LOCALAPPDATA%\Jagex\Old School Runescape` (else the profile's
  `AppData\Local`). Confirmed on this PC.
- **Linux**: the client runs under Wine, so the folder is in a Wine prefix, at
  `drive_c/users/<name>/AppData/Local/Jagex/Old School Runescape`. In order:
  `$WINEPREFIX`; Steam's Proton prefix of Old School RuneScape (app 1343370,
  `steamapps/compatdata/1343370/pfx`) in `~/.local/share/Steam`, `~/.steam/steam`,
  `~/.steam/root`, `$XDG_DATA_HOME/Steam`, the Flatpak (`~/.var/app/com.valvesoftware.Steam`)
  and Snap Steam, and every Steam library their `libraryfolders.vdf` names; `~/.wine`
  and the prefixes in it; Lutris's `~/Games` (two folders deep); Bolt's
  `~/.var/app/com.adamcake.Bolt` and `~/.local/share/bolt-launcher`. Each search looks
  into no more than 300 folders and checks no more than 300 names; a
  `libraryfolders.vdf` over 64 KB is not read; nothing on a network mount (NFS, SMB,
  sshfs, autofs and the like, from `/proc/self/mounts`), nor through a symlink that
  leads into one (links are read, not followed), is looked into, since a gone server can
  block for minutes (choose such a folder under Game folder instead). The Steam and Wine
  paths follow the usual prefix layout; Lutris and Bolt are guesses, not checked on a
  real install.
- **macOS**: not confirmed. `~/Library/Application Support/Jagex/Old School Runescape`,
  then the same under `~`, `~/Library/Caches` and `~/Library/Preferences`.

Wherever the client is, Settings › Game folder can point at it. Desktop accounts are
`pc-<id>` on every OS. The app refuses to write while the client runs: on Windows it asks
`tasklist` for `osclient.exe`; on Linux it reads `/proc` (a process named
`osclient.exe`, or running it under Wine); on macOS it lists the programs with `ps`
(`osclient`, `osclient.exe` or `Old School RuneScape` as the program, or as the program a
Wine, CrossOver or Whisky loader runs; never a mere argument, and never the app itself;
a guess until checked on a Mac). If that check fails, the app runs in a sandbox that
can't see the game (a Flatpak: `/.flatpak-info`, or `bwrap` as process 1), or `/proc`
shows no process but the app's own, the app can't tell: nothing is written to the game,
and the refusal says why ("Whether the game is running can't be told (…)"). toolbox,
distrobox and podman containers share the host's processes, so the check works there.

### Where things are kept

**Every setting is in one file, `settings.txt` in the backups folder** (the sync folder:
`/storage/emulated/0/Documents/bankstander/` on the phone, the folder you chose on the
desktop). So the settings survive a cleared cache and a reinstall, and the phone and the
PC share the backups folder's. It is plain text, one `key=value` per line:

```
# bankstander settings: one key=value per line. A line this build doesn't read is kept as it is.
keep_backups=last 20
removed_account=u0-5555555555555555555
edit_version.entryswaps=2
phone.font=noto_sans
phone.ui_scale=150
phone.last_account=u0-5555555555555555555
pc.ui_scale=125
```

- Shared by the phone and the PC: `keep_backups` (Keep backups), `removed_account` (one
  line per removed account) and `edit_version.<file>` (the file versions you chose to
  edit with Continue).
- Each device kind's own, under `phone.` or `pc.`: the Display settings and
  `last_account` (the account the next start opens).
- A line the app doesn't read (a newer build's, a comment) is kept when it writes the
  file; a value it can't read counts as that setting's default and changes nothing else.
  The app writes the whole file at once (never half of it), a second after your last
  change, and never over a file it couldn't read.
- On the phone the file is read with the first account read, and saved, through root,
  as every other file in the backups folder: without root a change is kept only until
  the app closes. So that the first frame already has your font and interface size, the
  phone keeps a start-up copy of its own Display settings (the `phone.` ones) in
  `no_backup/settings-start.txt`, refreshed after every read and write of
  `settings.txt`. It is only read at start: `settings.txt` wins as soon as it is read,
  and the copy is never written into it.
- On the desktop, until you choose a backups folder, the settings are kept in the app's
  `settings\settings.txt` and move into the backups folder's file once you choose one.
  Choosing another backups folder later keeps your `pc.` settings and the
  `edit_version` answers: they go into the new folder's file where it lacks them.
- The `edit_version` lines are one list both devices add to: a save adds this device's
  answers to the file's and never drops the other device's.

The backups folder on the desktop is the one you choose (the app suggests none); the
app's own folder is `%LOCALAPPDATA%\bankstander\` on Windows,
`$XDG_DATA_HOME/bankstander` (else `~/.local/share/bankstander`) on Linux and
`~/Library/Application Support/bankstander` on macOS. In it:

- `cache\`: the Wiki item list (`items.json`), item icons (`item-icons/<id>.png`, and
  `<id>.none` for an item RuneLite has no icon for, kept a week), the built RuneScape
  fonts (`fonts/`) and the game menus (`menus/`: the index and when it was last
  checked). Deleting it is safe: each is fetched or built again.
- `settings\`: the settings while no backups folder is chosen (see above).
- `drafts\`: the drafts of unsaved changes.
- `log.txt` (see "Install" below).

On the phone the cache is the app's cache dir (`/data/user/0/dev.bankstander.app/cache`);
the drafts, `log.txt` and `settings-start.txt` (the start-up copy above) are in
`no_backup/` of the app's data folder: never cleared with
the cache, and left out of Auto Backup and device transfer.

The bundled fonts (Noto Sans, Noto Emoji, emoji-icon-font) are subsets, to keep the APK
small: each keeps the symbols the app's sources use, and Noto Sans also Latin-1, Latin
Extended, the game's Windows-1252, punctuation and arrows. Any other character (a Greek
or Cyrillic folder name, say) shows as "◻". When the sources start using a new symbol,
`crates/bankstander/tests/glyph_coverage.rs` fails until the subsets are written again
from the full files in `crates/bankstander/assets/fonts/full/` with
`scripts/subset-fonts.sh`, which needs Python with fontTools (once:
`py -m pip install --user fonttools`).

## Android

Packaging: **cargo-apk** (NativeActivity, no Gradle). The APK holds one
`arm64-v8a` library, `libbankstander_android.so`. Accounts lists every account on both
profiles and opens one for editing; all
file access goes through `su` (grant the root prompt), one root shell per job, in the
global mount namespace (`su --mount-master` where the root manager has it). Tested with
KernelSU Next. A root command that never answers ends the job after the su timeout, even
when the root manager refuses the app's kill; the stuck shell is left to exit by itself. Saving
into a game folder also updates that account's snapshot in `current/`. The item list and icons are cached in the app's
cache dir (`/data/user/0/dev.bankstander.app/cache`); the settings (in the backups
folder) and the drafts are kept apart from it (see "Where things are kept" above).

### One-time toolchain setup (user-level, no admin)

The steps below are Windows' (Git Bash). On Linux or macOS the same five steps apply,
with the platform's downloads (`commandlinetools-linux-…` / `commandlinetools-mac-…`,
`sdkmanager` without `.bat`, a JDK 17 from the package manager or Temurin) and these
places, which `scripts/android-env.sh` looks in: the SDK in `~/Android/Sdk` (Linux) or
`~/Library/Android/sdk` (macOS), unless `ANDROID_HOME` or `ANDROID_SDK_ROOT` says
otherwise; the JDK from `JAVA_HOME`, else `/usr/lib/jvm/*17*` (Linux) or
`/usr/libexec/java_home -v 17` and `/Library/Java/JavaVirtualMachines` (macOS); the
signing folder in the app's own folder (`~/.local/share/bankstander/signing`, or under
`$XDG_DATA_HOME`; `~/Library/Application Support/bankstander/signing`).
`scripts/build-apk.sh` also needs `unzip`. Not yet tried on Linux or macOS.

Nothing here changes system settings; on Windows everything lives under `%LOCALAPPDATA%`.
You need a JDK because `crates/bankstander/build.rs` compiles a small Java helper,
`java/dev/bankstander/app/AndroidUi.java` (the phone's own text field laid over the
app's text fields for typing in place, the add dialog, the keyboard's height and the
window insets), into a dex with `javac` and the SDK's `d8`. cargo-apk packages no Java code,
so the dex is embedded in the `.so` and loaded at run time with
`InMemoryDexClassLoader`. Desktop builds skip this.

Git Bash:

```sh
# 1. Android SDK command-line tools -> %LOCALAPPDATA%\Android\Sdk\cmdline-tools\latest
mkdir -p /tmp/dl-cmdline && cd /tmp/dl-cmdline
curl -sSfL -o cmdline.zip https://dl.google.com/android/repository/commandlinetools-win-13114758_latest.zip
SDK="$LOCALAPPDATA/Android/Sdk"
mkdir -p "$SDK/cmdline-tools"
unzip -q cmdline.zip -d x && mv x/cmdline-tools "$SDK/cmdline-tools/latest"

# 2. JDK 17 (Temurin zip, the newest 17) -> %LOCALAPPDATA%\Programs\jdk-17.<version>,
#    where scripts/android-env.sh looks for it; sdkmanager (step 3) needs it too
mkdir -p /tmp/dl-jdk && cd /tmp/dl-jdk
curl -sSfL -o jdk.zip "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse"
unzip -q jdk.zip -d x && mkdir -p "$LOCALAPPDATA/Programs" && mv x/jdk-17* "$LOCALAPPDATA/Programs/"
export JAVA_HOME=$(ls -d "$LOCALAPPDATA"/Programs/jdk-17* | tail -n 1)

# 3. Platform, build-tools and NDK (answering "y" accepts only these packages' licenses)
unset ANDROID_SDK_HOME   # see the note below
yes y | "$SDK/cmdline-tools/latest/bin/sdkmanager.bat" --sdk_root="$SDK" \
    "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"

# 4. Rust target and packaging tool (cargo-apk pinned: see below)
rustup target add aarch64-linux-android
cargo install cargo-apk --version 0.10.0 --locked

# 5. A local signing key for release APKs (kept outside the repo; reuse it so
#    `adb install -r` can upgrade the app). Back up this signing folder: a phone only
#    takes an update signed with the same key.
D="$LOCALAPPDATA/bankstander/signing"; mkdir -p "$D"
PW=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
printf '%s' "$PW" > "$D/release.password"
keytool -genkeypair -keystore "$D/release.keystore" -storepass "$PW" -keypass "$PW" \
    -alias bankstander -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Bankstander (local sideload)"
```

cargo-apk is pinned to 0.10.0: `scripts/build-apk.sh` refuses another version before
its gate runs (and `scripts/android-env.sh` says so); one installed from git or a path is
refused too, because a different one may pass the 16 KB page flag
or the manifest settings on differently. Upstream (checked 2026-12-17): 0.10.0
(2023-11-30) is still its newest release; the repository (rust-mobile/cargo-apk) is not
archived and says nothing of deprecation, and still gets commits. If it is ever retired,
xbuild (rust-mobile/xbuild) is the way on.

Note: this PC has a user-level `ANDROID_SDK_HOME=C:\Android` (for the old adb in
that folder). sdkmanager and cargo-apk would write caches/keys to
`C:\Android\.android`, so the build shell unsets it and uses `ANDROID_USER_HOME`
instead (below).

### Build

Git Bash, from the repo root:

```sh
export PATH="/c/msys64/mingw64/bin:$PATH"   # MSYS2's GCC first (see "Desktop › Windows"); once per shell
source scripts/android-env.sh               # the Android env; once per shell
scripts/build-apk.sh                        # the gate (check.sh --strict), then the signed release APK
```

`scripts/android-env.sh` sets `ANDROID_HOME`, `ANDROID_NDK_ROOT`, `JAVA_HOME` (a JDK:
build.rs runs javac; a JRE there is replaced), `ANDROID_USER_HOME` (Windows only) and
the release keystore and its password from the signing folder
(`%LOCALAPPDATA%\bankstander\signing\` on Windows; see the setup above for Linux and
macOS), each unless already set, and unsets `ANDROID_SDK_HOME`. With no NDK it sets
nothing and says so. It picks its defaults by `uname -s` (`OSRS_HOST_OS` stands in for
it).
`scripts/build-apk.sh` first runs `scripts/check.sh --strict` and stops if it fails;
`--skip-check` leaves that out, only right after a green strict run of the same tree. It
then sources the env, builds the `bankstander-android` crate (not
`bankstander`: it holds the APK's settings, `[package.metadata.android]`, and is the
library cargo-apk packages) and checks that every native library in the APK loads on
16 KB-page devices (each LOAD segment aligned to 0x4000; an APK with none fails, "No
native library in …"). It ends with the version and size, and keeps a copy for a
rollback: `dist/bankstander-<version>-<commit>.apk` (the commit as the build label
shows it, with `-dirty` for uncommitted changes; `dist/` is git-ignored, and nothing
deletes from it). `dist/` is per checkout: a build in a worktree keeps its copy in that
worktree's `dist/`, not in the main checkout's. It warns when `dist/` already holds another build of the same version:
bump the version before putting that APK on the phone.

Output: `target/release/apk/bankstander.apk`, and its copy in `dist/`.

If rustc reports an internal compiler error during const evaluation
(seen twice, in `crc32fast` and `moxcms`, never when re-run), run the same
command again; the crates build fine on retry.

### Install

Bump the patch version (`version` in the root `Cargo.toml`) for each APK you put on the
phone: it is the build label and the APK's versionName and versionCode, so each APK is
told apart and `adb install -r` takes it as an update. Then:

```sh
/c/Android/platform-tools/adb.exe install -r target/release/apk/bankstander.apk
```

To roll back to an earlier build, install its copy from `dist/` (`-d` lets a lower
version replace a higher one; the app's data, settings and drafts stay):

```sh
ls -t dist/                                    # newest first: bankstander-<version>-<commit>.apk
/c/Android/platform-tools/adb.exe install -r -d dist/bankstander-0.1.1-abc1234.apk
```

The copies in `dist/` are signed with the same key, so the phone takes any of them. An
APK built before `dist/` existed is not there: check out its commit and rebuild it.

The app writes its log (Info and above, never text you typed) to `log.txt`: on the
desktop in the app's own folder (Windows `%LOCALAPPDATA%\bankstander\log.txt`), on the phone beside the drafts
(`/data/user/0/dev.bankstander.app/no_backup/log.txt`, which Clear cache keeps). At 1 MB it becomes `log.old.txt` and
a new file starts. **Copy log** (Settings › Results) puts the log's last 200 lines on the
clipboard, so a log reaches any messenger without adb. On the phone logcat still has the
lines: `/c/Android/platform-tools/adb.exe logcat -s bankstander:*`.

Closing the window while a job runs waits for the job: the top bar says "Will close when
this finishes: <job>" and the window closes when it is done.

### Known limits

- No screen reader on the phone: accesskit's Android adapter needs Java classes
  cargo-apk can't package, so TalkBack sees only the native text fields and the add
  dialog. The accessible names in the UI serve the desktop screen readers (Narrator,
  NVDA; Orca on Linux and VoiceOver on macOS through AccessKit too, untried).
- Linux and macOS: built and checked on Windows only (see "Desktop"); the macOS game
  folder and process name are unconfirmed.
- The Android-only code (`android.rs`, `AndroidUi.java`, `RootFs` over `su`) is built
  only by the APK build; desktop tests cover its pure parts (scripts, parsing).
- No cloud backup: the backups folder is plain files, so for an off-device copy point a
  folder-sync app at `Documents/bankstander/` on the phone.
- The backups folder holds account names and bank tags, and any app with storage access
  can read and change it. A changed copy is still format- and version-checked before
  the app writes it into the game.
- Device checks: not yet recorded (see `docs/device-checklist.md`).

## Third-party notes

`THIRD-PARTY-NOTICES.txt` holds every notice the app must carry: the code derived
from other projects, the embedded fonts (Noto Sans and Noto Emoji, OFL 1.1, and
emoji-icon-font, MIT; egui's own default fonts are not built in), the MinGW-w64 runtime that the
GNU toolchain links into the Windows app, and the licences of all the Rust crates the
Windows, Linux, macOS and Android builds are made from (`about.toml` and `deny.toml`
list those targets). The app embeds it and shows it under **Licences**
beside the build label at the foot of Settings (on the phone too). After a
dependency change, regenerate it from the repo root (cargo-about 0.9;
`about.toml` and the template `about.hbs` hold the settings and the hand-written
part):

```sh
cargo about generate about.hbs | tr -d '\r' > THIRD-PARTY-NOTICES.txt
cargo deny check    # deny.toml: licences mirror about.toml; chrono's and zbus's "unmaintained" are accepted
```

- Cache formats (`osrs-js5`, `osrs-menus`' archive and definition loaders,
  `osrs-fonts/src/sprite.rs`): follow RuneLite's `cache` module, BSD-2-Clause,
  Copyright (c) 2016-2017 Adam. The notice is in `crates/osrs-js5/src/lib.rs`.
- Herb labels (`crates/bankstander/src/herb_labels.rs`): the herb and herb-seed label names are from
  RuneLite's Item Identification plugin (`ItemIdentification.java`), BSD-2-Clause,
  Copyright (c) 2019 Hydrox6. The licence notice is kept in that file.
- The bitmap-font writer (`crates/osrs-fonts/src/ttf.rs`) is ported from Scim.GG (MIT);
  the notice is kept in that file.
- `crates/osrs-items/tests/fixtures/wiki_page.json` is a page of the Old School
  RuneScape Wiki's item data (https://oldschool.runescape.wiki), licensed CC BY-NC-SA
  3.0. It is test data only and is not built into the app.
