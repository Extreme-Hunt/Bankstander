#!/usr/bin/env bash
# Builds the release APK (target/release/apk/bankstander.apk) and checks that its native
# library loads on 16 KB-page devices: every LOAD segment aligned to 0x4000 or more.
# Bump the patch version (Cargo.toml) for each APK put on the phone.
set -euo pipefail
cd "$(dirname "$0")/.."

# shellcheck source=android-env.sh
source scripts/android-env.sh || { echo "Install the NDK, or set ANDROID_NDK_ROOT (see README, Android)." >&2; exit 1; }

# cargo-apk builds its own CARGO_ENCODED_RUSTFLAGS from RUSTFLAGS and ignores the
# rustflags of .cargo/config.toml, so the 16 KB page size is passed here too.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
cargo apk build -p bankstander-android --release

so=target/aarch64-linux-android/release/libbankstander_android.so
readelf=$(ls "$ANDROID_NDK_ROOT"/toolchains/llvm/prebuilt/*/bin/llvm-readelf* 2>/dev/null | head -n 1)
[ -n "$readelf" ] || { echo "No llvm-readelf in $ANDROID_NDK_ROOT" >&2; exit 1; }
loads=$("$readelf" -lW "$so" | grep -E '^ *LOAD ') || true
[ -n "$loads" ] || { echo "No LOAD segments in $so" >&2; exit 1; }
echo "$loads"
while read -r align; do
    if [ $((align)) -lt $((0x4000)) ]; then
        echo "FAILED: a LOAD segment of $so is aligned to $align, below 0x4000 (16 KB pages)." >&2
        exit 1
    fi
done < <(awk '{print $NF}' <<<"$loads")
echo "LOAD alignment 0x4000 OK"

apk=target/release/apk/bankstander.apk
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
echo "Built $apk: version $version, $(wc -c < "$apk") bytes"
