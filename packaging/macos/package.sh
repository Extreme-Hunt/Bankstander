#!/usr/bin/env bash
# Build and package Bankstander for macOS 11 and later, one universal binary (Apple silicon
# and Intel). After ReasonCraft's packaging/macos/package.sh, cut down: ad hoc signed only.
#
#   $DIST/bankstander-<version>-macos-universal.dmg   Bankstander.app; drag it to Applications
#
# Ad hoc signed, not notarized: Gatekeeper blocks the first launch until it is allowed (macOS 15
# and later: System Settings > Privacy & Security > Open Anyway; macOS 11 to 14: right-click >
# Open). Run on a Mac with Xcode's command line tools; DIST defaults to dist/release.
#
# Usage: packaging/macos/package.sh [--skip-build]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/macos"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
DIST="$(cd "$DIST" && pwd)"
SKIP_BUILD=0
case "${1:-}" in
  "") ;;
  --skip-build) SKIP_BUILD=1 ;;
  *) echo "usage: $0 [--skip-build]" >&2; exit 2 ;;
esac

VERSION="$(awk '/^\[/{p = ($0 == "[workspace.package]")} p && /^version *=/{gsub(/.*= *"|".*/, ""); print; exit}' "$ROOT/Cargo.toml")"
[[ -n "$VERSION" ]] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
export MACOSX_DEPLOYMENT_TARGET=11.0
WORK="$TARGET_DIR/macos-package"
APP="$WORK/Bankstander.app"
DMG="$DIST/bankstander-$VERSION-macos-universal.dmg"

if [[ "$SKIP_BUILD" = 0 ]]; then
  echo "==> building Bankstander $VERSION for macOS (universal)"
  args=()
  for t in "${TARGETS[@]}"; do
    (cd "$ROOT" && rustup target add "$t")
    args+=(--target "$t")
  done
  (cd "$ROOT" && cargo build --release --locked -p bankstander "${args[@]}")
fi

rm -rf "$WORK"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
inputs=()
for t in "${TARGETS[@]}"; do inputs+=("$TARGET_DIR/$t/release/bankstander"); done
lipo -create -output "$APP/Contents/MacOS/Bankstander" "${inputs[@]}"
chmod 755 "$APP/Contents/MacOS/Bankstander"
lipo -info "$APP/Contents/MacOS/Bankstander"

# The icon, from the 256 px window icon (macOS scales it for the larger sizes).
ICONSET="$WORK/Bankstander.iconset"
mkdir -p "$ICONSET"
for s in 16 32 128 256; do
  sips -z "$s" "$s" "$ROOT/crates/bankstander/assets/icon/window.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
done
for s in 16 128; do cp "$ICONSET/icon_$((s * 2))x$((s * 2)).png" "$ICONSET/icon_${s}x${s}@2x.png"; done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Bankstander.icns"

sed -e "s/@VERSION@/${VERSION%%-*}/g" "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"
cp "$ROOT/README.md" "$ROOT/THIRD-PARTY-NOTICES.txt" "$ROOT/LICENSE" "$APP/Contents/Resources/"
xattr -cr "$APP"
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict --verbose=2 "$APP"

echo "==> $DMG"
DMG_SRC="$WORK/dmg"
mkdir -p "$DMG_SRC"
cp -R "$APP" "$DMG_SRC/"
ln -s /Applications "$DMG_SRC/Applications"
rm -f "$DMG"
hdiutil create -volname "Bankstander $VERSION" -srcfolder "$DMG_SRC" -ov -format UDZO "$DMG"
echo "wrote $DMG"
