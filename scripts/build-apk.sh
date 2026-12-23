#!/usr/bin/env bash
# Builds the release APK (target/release/apk/bankstander.apk) and checks that its native
# library loads on 16 KB-page devices: every LOAD segment aligned to 0x4000 or more. Then
# keeps a copy, dist/bankstander-<version>-<commit>.apk (git-ignored), for a rollback.
# Bump the patch version (Cargo.toml) for each APK put on the phone.
#
# It runs the gate, scripts/check.sh --strict, first. --skip-check leaves that out: only
# right after a green strict run of the same tree.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() { echo "usage: scripts/build-apk.sh [--skip-check]"; }
check=1
for arg in "$@"; do
    case "$arg" in
        --skip-check) check=0 ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

# The pinned cargo-apk (see android-env.sh): another version may pass the flags below on
# differently. Checked before the gate, which takes minutes. One installed from git or a
# path lists another line and is refused too. The list is read whole before grep, so a
# grep that stops early can't fail the pipe (pipefail).
installed=$(cargo install --list)
grep -x 'cargo-apk v0\.10\.0:' <<<"$installed" >/dev/null || {
    echo "cargo-apk 0.10.0 is needed: cargo install cargo-apk --version 0.10.0 --locked" >&2
    exit 1
}

if [ "$check" = 1 ]; then
    bash scripts/check.sh --strict
else
    echo "(skipped scripts/check.sh --strict: --skip-check)"
fi

# shellcheck source=android-env.sh
source scripts/android-env.sh || { echo "Install the NDK, or set ANDROID_NDK_ROOT (see README, Android)." >&2; exit 1; }
# Git Bash has it; a Linux or macOS machine may not (the APK is read with it below).
command -v unzip >/dev/null 2>&1 || { echo "unzip is needed to check the APK; install it (e.g. apt install unzip)." >&2; exit 1; }

# cargo-apk builds its own CARGO_ENCODED_RUSTFLAGS from RUSTFLAGS and ignores the
# rustflags of .cargo/config.toml, so the 16 KB page size is passed here too.
# The source paths compiled in (panic locations) say `~` for the home folder, which holds the
# cargo registry, the toolchains and usually the repo: the APK may go on a public release, and
# the home folder's path names the build PC's user. RUSTFLAGS is split on spaces, so a home
# folder with a space in its path is refused.
home_native="$(cygpath -w "$HOME" 2>/dev/null || printf '%s' "$HOME")"
case "$home_native" in
    *" "*) echo "The home folder's path has a space ($home_native): the APK would name it; build from another account." >&2; exit 1 ;;
esac
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384 --remap-path-prefix=$home_native=~"
cargo apk build -p bankstander-android --release

# Every native library packed in the APK, as packed (not the copy in target/).
target="${CARGO_TARGET_DIR:-target}"
apk="$target/release/apk/bankstander.apk"
readelf=$(ls "$ANDROID_NDK_ROOT"/toolchains/llvm/prebuilt/*/bin/llvm-readelf* 2>/dev/null | head -n 1)
[ -n "$readelf" ] || { echo "No llvm-readelf in $ANDROID_NDK_ROOT" >&2; exit 1; }
libs=$(mktemp -d)
trap 'rm -rf "$libs"' EXIT
# By exact name: Git Bash's unzip matches no wildcard here.
# No .so: grep finds nothing, which is not an error here; the check below says so.
unzip -Z1 "$apk" | { grep '\.so$' || true; } | while IFS= read -r name; do unzip -q -o "$apk" "$name" -d "$libs"; done
found=0
while IFS= read -r so; do
    found=1
    loads=$("$readelf" -lW "$so" | grep -E '^ *LOAD ') || true
    [ -n "$loads" ] || { echo "No LOAD segments in ${so#"$libs"/}" >&2; exit 1; }
    echo "${so#"$libs"/}:"
    echo "$loads"
    while read -r align; do
        if [ $((align)) -lt $((0x4000)) ]; then
            echo "FAILED: a LOAD segment of ${so#"$libs"/} is aligned to $align, below 0x4000 (16 KB pages)." >&2
            exit 1
        fi
    done < <(awk '{print $NF}' <<<"$loads")
done < <(find "$libs" -name '*.so')
[ "$found" = 1 ] || { echo "No native library in $apk" >&2; exit 1; }
echo "LOAD alignment 0x4000 OK"

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
echo "Built $apk: version $version, $(wc -c < "$apk") bytes"

# A copy to roll back to, named as the build label names it (commit, "-dirty" when the
# tree differs from it). Another commit's APK of the same version means a forgotten bump.
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain --untracked-files=normal -- crates Cargo.toml Cargo.lock THIRD-PARTY-NOTICES.txt)" ] || commit="$commit-dirty"
mkdir -p dist
for old in dist/bankstander-"$version"-*.apk; do
    [ -e "$old" ] && [ "$old" != "dist/bankstander-$version-$commit.apk" ] || continue
    echo "WARNING: $old is another build of version $version: bump the version in Cargo.toml before putting this one on the phone." >&2
done
cp "$apk" "dist/bankstander-$version-$commit.apk"
echo "Kept dist/bankstander-$version-$commit.apk"
