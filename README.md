# Bankstander

An editor for the game's own settings files: menu entry swaps, shift-click swaps, bank
tags and hidden ground items, for every Jagex account on the phone (Android, with root) and
on the PC client. It edits the game's files and backs them up before every save. The
sync folder (`bankstander`) holds one folder per account, `osrs_backups/<place>-<id>/`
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

## Desktop (Windows)

Build with rustup's `cargo`: `rust-toolchain.toml` pins Rust 1.100.1 (bump it on
purpose). On Windows the build uses the GNU toolchain with MSYS2's MINGW64 GCC as the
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

```sh
cargo test --workspace     # about a minute warm
cargo run -p bankstander   # starts on the Accounts screen
cargo run -p bankstander -- <folder>   # or open a folder of game files
```

There is no CI (the repo has no remote): `scripts/check.sh` runs clippy (warnings are
errors), the tests, `cargo deny check` and, when `ANDROID_NDK_ROOT` is set (see
"Build (per shell)"), `cargo apk check`. `scripts/install-hooks.sh` makes it the
pre-commit hook (opt-in). Each ignored test says in its `#[ignore = "…"]` why it is left
out of the usual run: the root-script tests under bash (the phone's own shell is not), the
benchmarks, a check against a real file, the screenshot tests (see "Settings" below), and
two that download from archive.openrs2.org:

```sh
scripts/check.sh
cargo test -p osrs-sync -- --ignored sh_            # needs a POSIX sh (Git Bash) and /tmp
cargo test --release -p bankstander bench_ -- --ignored --nocapture
OSRS_PREFS_CHECK=<a real preferences2.dat> cargo test -p osrs-formats -- --ignored local_file
cargo test -p osrs-fonts -p osrs-menus -- --ignored live_   # downloads from archive.openrs2.org
```

## Using the app

### How editing works

- **Open an account.** The app starts on **Accounts**: one card per account (on the phone
  the Personal and the Work profile, on the PC the PC client). Tap a card to open that
  account's game files. The app opens the account you edited last, and the bar at the top
  of every screen says which account is open and how many changes it has.
- **Edit.** **Swaps**, **Bank** and **Ground items** edit the open account. **Undo** (the
  bar's button, or Ctrl+Z; Ctrl+Shift+Z redoes) takes back an edit; scrolling never moves
  anything (hold an item for a moment to drag it).
- **Save.** Save writes the changed files into the game's own folder. It makes a backup of
  each file first, in `osrs_backups/<place>-<id>/`, and says so in a toast with **Restore**.
  It refuses while the game runs (on the phone, **Force close game** is offered), because
  the game would overwrite the files when it exits. Ctrl+S on the desktop. Save also keeps
  the account's snapshot in `current/<place>-<id>/` in step.
- **When the game changed the files meanwhile.** On return to the app, files you haven't
  edited are read again quietly. If you edited a file the game also changed, Save asks:
  **Keep my edits** keeps yours and the game's other changes (it asks about a tag, list or
  line only when both sides changed that very one), **Use the game's** drops your edits to
  that file. A backup is made first.
- **Discard** (in the changes sheet, tap "N changes") drops every unsaved edit.
- **Drafts.** Unsaved edits are kept as a draft in the app's private storage (every 30 s
  while there are some, and when the app closes or goes to the background). At the next
  start the app offers them back on the same account. If the game changed a file since,
  Restore merges the draft's edits with the game's newer version as Keep my edits does,
  and asks only where both changed the same tag or menu (drafts from before this
  version go back whole, and the question says so). Save and Discard remove the draft.
- **Layout.** One app, three sizes: **Compact** (a phone upright: the screens are in a
  bottom navigation), **Medium** (tabs along the top) and **Expanded** (a desktop window or
  a tablet: the lists and their editors sit side by side). Settings is the gear.
- **Desktop keys.** Ctrl+S saves, Ctrl+1 to Ctrl+4 pick a screen, Ctrl+F searches,
  Ctrl+Z undoes, Escape closes the innermost open thing.

### Accounts

A card's menu (the three dots):

- **Copy settings to other accounts…**: copies the account's three files over those of the
  accounts you tick (none are ticked at first). It refreshes the source's snapshot from its
  game files first, backs up what it replaces, refuses while the game runs, and warns before
  replacing a game file that changed since the last copy (each Save and Copy records, per
  account, a hash of every file in `current/<place>-<id>/synced.txt`). If the account it
  copies from is open with unsaved edits, it offers "Save and copy" or "Copy without them"
  (the edits stay open, unsaved); if a ticked account is open with unsaved edits, it asks "Save
  first" or "Discard" before copying over them.
- **Backups…**: the account's backup sets, newest first. Tapping one restores it into the
  game (the current game files are backed up first, so a restore can itself be restored),
  and refuses while the game runs. A backup is skipped when the newest one already holds the
  same bytes. Backups are named in UTC with a `Z` (`entryswaps_20261025_013000Z.dat`), so the
  hour that comes twice when clocks go back keeps them in order; older names without the `Z`
  are read as the device's local time. Times are shown in local time. Update the app on both
  the phone and the PC: an older build doesn't list `Z` backups (it leaves them alone).
- **Remove from list**: hides the account (listed in the backups folder's
  `removed-accounts.txt`); **Bring back** under "Removed accounts" undoes it. Nothing is
  deleted. Under "Custom" backups, bringing back an account that has more backups than that
  number first asks before its oldest backups are deleted.
- **Delete…**: deletes the account's game folder on this device, its snapshot and its
  backups, after listing exactly those folders and a tick.

### Settings

- **Keep backups**: "Forever" (the default: no backup is ever deleted) or "Custom", a
  number of backups to keep (5 or more, digits only), kept in the backups folder's
  `backup-retention.txt` so the phone and the PC share it. The number counts per account
  and per file. Choosing a smaller number lists what it would delete (per account and
  file, from which date) and deletes only that after "Delete old backups". After that,
  Save, Copy settings and Restore delete the oldest backups beyond that number of the
  accounts they backed up; never a backup the run made or restored from, never a removed
  account's, and none of a file whose fresh backup is named older than the ones kept (a
  clock set back). A backup that can't be deleted is a failed line in Results, but the run
  itself still succeeded.
- **Item list, fonts and menus**: **Refresh item list** (OSRS Wiki), **Refresh fonts** (the
  RuneScape fonts) and **Refresh menus** (the game menus, from the newest OpenRS2 cache;
  **Update menus** appears when a newer cache is out). The menus load at start-up and are
  checked against OpenRS2 at most once a day; a newer cache is never downloaded unasked.
- **Display**: **Font** (RuneScape, the default, or Noto Sans for every text; until the
  RuneScape fonts are built Noto Sans is used either way), **Interface size** (desktop:
  100/125/150/200 %, also Ctrl+= / Ctrl+- / Ctrl+0; until one is picked a window at
  least 2200 pt wide starts at 125 %), and herb labels on item slots.
- **Backups folder** and **Open folder…** (desktop): where the backups live, and an
  advanced way to edit any folder holding files with the game's names (its backups go to
  `osrs_backups/<folder name>/` of the backups folder).
- **Results**: the last runs, with every line of what they did.
- **Licences**: the third-party notices (see below) and where the item data comes from,
  beside the build label.

UI tests drive the real screens headless with `egui_kittest` (synthetic input in the
app's own event queue, on the `osrs-formats` test fixtures; no test reads the repo's
`current/`). Review screenshots are
rendered with wgpu by an ignored test:
`cargo test -p bankstander screenshots -- --ignored` (writes `*.png` into the
git-ignored `.superpowers/sdd/2026-12-02-bankstander/`, which must exist; they show game
art, so they are never committed).

It caches in `%LOCALAPPDATA%\bankstander\cache\` (on the phone, the app's cache dir):
the Wiki item list (`items.json`), item icons (`item-icons/<id>.png`, and `<id>.none`
for an item RuneLite has no icon for, kept a week), and in `fonts/` the built
RuneScape fonts and the game menus index. Deleting the folder is safe: each is
fetched or built again. On Linux and macOS the app's folder (cache, drafts, log) is
`$XDG_DATA_HOME/bankstander` (else `~/.local/share/bankstander`) and
`~/Library/Application Support/bankstander`; Windows is as above.

## Android

Packaging: **cargo-apk** (NativeActivity, no Gradle). The APK holds one
`arm64-v8a` library, `libbankstander_android.so`. Accounts lists every account on both
profiles and opens one for editing; all
file access goes through `su` (grant the root prompt), one root shell per job, in the
global mount namespace (`su --mount-master` where the root manager has it). Tested with
KernelSU Next. A root command that never answers ends the job after the su timeout, even
when the root manager refuses the app's kill; the stuck shell is left to exit by itself. Saving
into a game folder also updates that account's snapshot in `current/`. The item list and icons are cached in the app's
cache dir (`/data/user/0/dev.bankstander.app/cache`).

### One-time toolchain setup (user-level, no admin)

Nothing here changes system settings; everything lives under `%LOCALAPPDATA%`.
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

# 2. Platform, build-tools and NDK (answering "y" accepts only these packages' licenses)
unset ANDROID_SDK_HOME   # see the note below
export JAVA_HOME="/c/Program Files/Eclipse Adoptium/jre-17.0.21.9-hotspot"
yes y | "$SDK/cmdline-tools/latest/bin/sdkmanager.bat" --sdk_root="$SDK" \
    "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"

# 3. JDK 17 (Temurin zip) -> %LOCALAPPDATA%\Programs\jdk-17.0.21.1+2
mkdir -p /tmp/dl-jdk && cd /tmp/dl-jdk
curl -sSfL -o jdk.zip "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse"
unzip -q jdk.zip -d x && mkdir -p "$LOCALAPPDATA/Programs" && mv x/jdk-17.0.21.1+2 "$LOCALAPPDATA/Programs/"

# 4. Rust target and packaging tool
rustup target add aarch64-linux-android
cargo install cargo-apk --locked          # v0.10.0

# 5. A local signing key for release APKs (kept outside the repo; reuse it so
#    `adb install -r` can upgrade the app)
D="$LOCALAPPDATA/bankstander/signing"; mkdir -p "$D"
PW=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
printf '%s' "$PW" > "$D/release.password"
keytool -genkeypair -keystore "$D/release.keystore" -storepass "$PW" -keypass "$PW" \
    -alias bankstander -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Bankstander (local sideload)"
```

Note: this PC has a user-level `ANDROID_SDK_HOME=C:\Android` (for the old adb in
that folder). sdkmanager and cargo-apk would write caches/keys to
`C:\Android\.android`, so the build shell unsets it and uses `ANDROID_USER_HOME`
instead (below).

### Build (per shell)

Git Bash, from the repo root:

```sh
export PATH="/c/msys64/mingw64/bin:$PATH"   # MSYS2's GCC first (see "Desktop")
unset ANDROID_SDK_HOME
export ANDROID_USER_HOME="$LOCALAPPDATA\\Android\\user-home"
export ANDROID_HOME="$LOCALAPPDATA\\Android\\Sdk"
export ANDROID_NDK_ROOT="$LOCALAPPDATA\\Android\\Sdk\\ndk\\26.3.11579264"
export JAVA_HOME="$LOCALAPPDATA\\Programs\\jdk-17.0.21.1+2"   # a JDK: build.rs runs javac
export CARGO_APK_RELEASE_KEYSTORE="$LOCALAPPDATA\\bankstander\\signing\\release.keystore"
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$(cat "$LOCALAPPDATA/bankstander/signing/release.password")"

cargo apk check -p bankstander-android            # after touching Android-only code
cargo apk build -p bankstander-android --release  # the signed APK
```

Build the `bankstander-android` crate, not `bankstander`: it holds the APK's settings
(`[package.metadata.android]`) and is the library cargo-apk packages.

Output: `target/release/apk/bankstander.apk`.

If rustc reports an internal compiler error during const evaluation
(seen twice, in `crc32fast` and `moxcms`, never when re-run), run the same
command again; the crates build fine on retry.

### Install

```sh
/c/Android/platform-tools/adb.exe install -r target/release/apk/bankstander.apk
```

Logs: `/c/Android/platform-tools/adb.exe logcat -s bankstander:*`

On Windows the app writes its log (Info and above, never text you typed) to
`%LOCALAPPDATA%\bankstander\log.txt`; at 1 MB it becomes `log.old.txt` and a new file
starts. Closing the window while a job runs waits for the job: the top bar says
"Will close when this finishes: <job>" and the window closes when it is done.

### Known limits

- No screen reader on the phone: accesskit's Android adapter needs Java classes
  cargo-apk can't package, so TalkBack sees only the native text fields and the add
  dialog. The accessible names in the UI serve the desktop screen readers (Narrator,
  NVDA), which the Windows build supports through AccessKit.
- The Android-only code (`android.rs`, `AndroidUi.java`, `RootFs` over `su`) is built
  only by the APK build; desktop tests cover its pure parts (scripts, parsing).
- No cloud backup: the backups folder is plain files, so for an off-device copy point a
  folder-sync app at `Documents/bankstander/` on the phone.

## Third-party notes

`THIRD-PARTY-NOTICES.txt` holds every notice the app must carry: the code derived
from other projects, the embedded fonts (Noto Sans and Noto Emoji, OFL 1.1, and
emoji-icon-font, MIT; egui's own default fonts are not built in), the MinGW-w64 runtime that the
GNU toolchain links into the Windows app, and the licences of all the Rust crates it
is built from. The app embeds it and shows it under **Licences**
beside the build label at the foot of Settings (on the phone too). After a
dependency change, regenerate it from the repo root (cargo-about 0.9;
`about.toml` and the template `about.hbs` hold the settings and the hand-written
part):

```sh
cargo about generate about.hbs | tr -d '\r' > THIRD-PARTY-NOTICES.txt
cargo deny check    # deny.toml: licences mirror about.toml; chrono's "unmaintained" is accepted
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
