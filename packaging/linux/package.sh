#!/usr/bin/env bash
# Build and package Bankstander for Linux (the host's architecture, x86_64 or aarch64).
# After ReasonCraft's packaging/linux/package.sh, cut down (no deb, rpm or Flatpak):
#
#   $DIST/bankstander-<version>-linux-<arch>.tar.gz    bin/bankstander and share/ (the desktop
#                                                      entry and icons) in one folder: unpack with
#                                                      tar -xzf <file> -C ~/.local --strip-components=1
#   $DIST/bankstander-<version>-linux-<arch>.AppImage  one file, runs on any distro with a glibc
#                                                      at least the build host's
#
# Usage: packaging/linux/package.sh [--skip-build]
#
# Needs: cargo (and a C compiler, see README "Desktop > Linux"), curl and sha256sum (appimagetool
# and its runtime are downloaded once into target/, pinned and checked by SHA-256). Build on an
# old distro (the release workflow: Ubuntu 22.04, glibc 2.35) so the binary runs on newer ones.
# DIST defaults to dist/release.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/linux"
ICONS="$ROOT/crates/bankstander/assets/icon"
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

# The version lives in one place: [workspace.package] version in the root Cargo.toml.
VERSION="$(awk '/^\[/{p = ($0 == "[workspace.package]")} p && /^version *=/{gsub(/.*= *"|".*/, ""); print; exit}' "$ROOT/Cargo.toml")"
[[ -n "$VERSION" ]] || { echo "error: no [workspace.package] version in Cargo.toml" >&2; exit 1; }
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64) ;;
  aarch64 | arm64) ARCH=aarch64 ;;
  *) echo "unsupported architecture $ARCH" >&2; exit 2 ;;
esac
BASENAME="bankstander-$VERSION-linux-$ARCH"
echo "==> Bankstander $VERSION for Linux $ARCH"

if [[ "$SKIP_BUILD" = 0 ]]; then
  (cd "$ROOT" && cargo build --release --locked -p bankstander)
fi

WORK="$TARGET_DIR/linux-package"
STAGE="$WORK/root"
rm -rf "$WORK"

# ---- the tree both formats share ---------------------------------------------------------------
install -Dm755 "$TARGET_DIR/release/bankstander" "$STAGE/usr/bin/bankstander"
install -Dm644 "$HERE/Bankstander.desktop" "$STAGE/usr/share/applications/Bankstander.desktop"
install -Dm644 "$ICONS/window.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/bankstander.png"
install -Dm644 "$ICONS/bankstander.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/bankstander.svg"
install -Dm644 "$ROOT/README.md" "$STAGE/usr/share/doc/bankstander/README.md"
install -Dm644 "$ROOT/THIRD-PARTY-NOTICES.txt" "$STAGE/usr/share/doc/bankstander/THIRD-PARTY-NOTICES.txt"
install -Dm644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/bankstander/LICENSE"
chmod -R u+rwX,go+rX,go-w "$STAGE"
if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$STAGE/usr/share/applications/Bankstander.desktop"
fi

# ---- .tar.gz -----------------------------------------------------------------------------------
mkdir -p "$WORK/tar"
cp -R "$STAGE/usr" "$WORK/tar/$BASENAME"
tar -C "$WORK/tar" --sort=name --owner=0 --group=0 --numeric-owner -cf - "$BASENAME" | gzip -n >"$DIST/$BASENAME.tar.gz"
echo "wrote $DIST/$BASENAME.tar.gz"

# ---- AppImage ----------------------------------------------------------------------------------
APPIMAGETOOL_VERSION=1.9.1
# appimagetool would otherwise embed type2-runtime's `continuous` build, unchecked.
RUNTIME_VERSION=20251108
# The GitHub release assets' SHA-256 digests (as ReasonCraft pins them).
case "$ARCH" in
  x86_64)
    APPIMAGETOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
  aarch64)
    APPIMAGETOOL_SHA256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    RUNTIME_SHA256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
esac
# Downloads $1 to $3 once and checks it against SHA-256 $2, the cached copy again on every run.
fetch_pinned() {
  local url="$1" sha="$2" target="$3"
  if [[ ! -x "$target" ]]; then
    curl --proto '=https' -fsSL -o "$target.download" "$url"
    printf '%s  %s\n' "$sha" "$target.download" | sha256sum -c -
    chmod 755 "$target.download"
    mv "$target.download" "$target"
  fi
  printf '%s  %s\n' "$sha" "$target" | sha256sum -c -
}
TOOL="$TARGET_DIR/appimagetool-$APPIMAGETOOL_VERSION-$ARCH.AppImage"
fetch_pinned "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-$ARCH.AppImage" \
  "$APPIMAGETOOL_SHA256" "$TOOL"
RUNTIME="$TARGET_DIR/appimage-runtime-$RUNTIME_VERSION-$ARCH"
fetch_pinned "https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_VERSION/runtime-$ARCH" \
  "$RUNTIME_SHA256" "$RUNTIME"

APPDIR="$WORK/Bankstander.AppDir"
cp -a "$STAGE" "$APPDIR"
ln -s usr/bin/bankstander "$APPDIR/AppRun"
cp "$HERE/Bankstander.desktop" "$APPDIR/Bankstander.desktop"
cp "$ICONS/window.png" "$APPDIR/bankstander.png"
ln -s bankstander.png "$APPDIR/.DirIcon"
# Extract-and-run: works without FUSE (containers, CI). The output embeds the pinned static
# runtime, so users don't need libfuse2 either.
OUT="$DIST/$BASENAME.AppImage"
ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream --runtime-file "$RUNTIME" "$APPDIR" "$OUT"
echo "wrote $OUT"
