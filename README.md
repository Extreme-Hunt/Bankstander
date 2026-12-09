# Bankstander

The sync folder holds one folder per Jagex account, `current/<place>-<id>/` and
`osrs_backups/<place>-<id>/` (see `sync-folder.md`).

Crates:

- `osrs-formats`: readers/writers for `preferences2.dat`, `entryswaps*.dat`.
- `osrs-sync`: file layout, pull/push/save, root (`su`) file access on Android.
- `osrs-items`: OSRS Wiki item list, and item icons from RuneLite.
- `bankstander`: the egui app (desktop binary + Android `cdylib`).

## Desktop (Windows)

```sh
cargo test                      # whole workspace
cargo run -p bankstander        # starts on the Sync screen
cargo run -p bankstander -- current/u0-<id>   # or open a folder directly
```

The app starts on the **Sync** screen: every account's game folder and its copy in
`current/`, Pull PC / Push PC (asks for the sync folder once and remembers it),
and "Open folder…" (an account's `current/<place>-<id>/` folder, a game folder, or any
folder of files with the game's names) for editing. Save lists the files it will
write and backs each one up first: an account's `current/<place>-<id>/` into
`osrs_backups/<place>-<id>/`, a game folder `users/<id>/` into `osrs_backups/pc-<id>/`,
any other folder into `osrs_backups/<folder name>/` of the sync folder.

UI tests drive the real screens headless with `egui_kittest` (synthetic input in the
app's own event queue, on the `osrs-formats` test fixtures; no test reads the repo's
`current/`). Review screenshots are
rendered with wgpu by an ignored test:
`cargo test -p bankstander screenshots -- --ignored` (writes
`.superpowers/sdd/2026-12-02-bankstander/task-10b-*.png`).

It caches the Wiki item list and icons in `%LOCALAPPDATA%\bankstander\cache\`
(`items.json`, `icons/<id>.png`); "Refresh item list" downloads the list again.

## Android

Packaging: **cargo-apk** (NativeActivity, no Gradle). The APK holds one
`arm64-v8a` library, `libbankstander_app.so`. The Sync screen shows the status and runs
Pull and Push for every account on both profiles, and
opens an account's game folder or its `current/<place>-<id>/` copy for editing; all
file access goes through `su --mount-master` (grant the root prompt). Saving into a
game folder also updates that account's copy in `current/`. The item list and icons are cached in the app's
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
unset ANDROID_SDK_HOME
export ANDROID_USER_HOME="$LOCALAPPDATA\\Android\\user-home"
export ANDROID_HOME="$LOCALAPPDATA\\Android\\Sdk"
export ANDROID_NDK_ROOT="$LOCALAPPDATA\\Android\\Sdk\\ndk\\26.3.11579264"
export JAVA_HOME="$LOCALAPPDATA\\Programs\\jdk-17.0.21.1+2"   # a JDK: build.rs runs javac
export CARGO_APK_RELEASE_KEYSTORE="$LOCALAPPDATA\\bankstander\\signing\\release.keystore"
export CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$(cat "$LOCALAPPDATA/bankstander/signing/release.password")"

cargo apk build -p bankstander --lib --release
```

`--lib` is required: without it cargo-apk also tries the desktop binary and
panics ("Bin is not compatible with Cdylib") after signing.

Output: `target/release/apk/bankstander.apk`.

If rustc reports an internal compiler error during const evaluation
(seen twice, in `crc32fast` and `moxcms`, never when re-run), run the same
command again; the crates build fine on retry.

### Install

```sh
/c/Android/platform-tools/adb.exe install -r target/release/apk/bankstander.apk
```

Logs: `/c/Android/platform-tools/adb.exe logcat -s bankstander:*`

## Third-party notes

`THIRD-PARTY-NOTICES.txt` holds every notice the app must carry: the code derived
from other projects, the embedded Pixelify Sans font, and the licences of all the
Rust crates it is built from. The app embeds it and shows it under **Licences**
beside the build label at the foot of the Sync screen (on the phone too). After a
dependency change, regenerate it from the repo root (cargo-about 0.9;
`about.toml` and the template `about.hbs` hold the settings and the hand-written
part):

```sh
cargo about generate about.hbs | tr -d '\r' > THIRD-PARTY-NOTICES.txt
cargo deny check advisories    # deny.toml: chrono's "unmaintained" is accepted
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
