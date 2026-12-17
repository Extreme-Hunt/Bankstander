#!/usr/bin/env bash
# Tests scripts/android-env.sh's defaults per OS on made-up folders (nothing installed is
# used; a stand-in cargo answers `cargo install --list`). scripts/check.sh runs it.
#
#   bash scripts/test-android-env.sh
#
# Prints only the made-up paths it sets up, never the real environment.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
printf '#!/bin/bash\necho "cargo-apk v0.10.0:"\n' > "$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo"

failed=0
# run <os> <var=value...>: sources android-env.sh in a clean env; prints JAVA_HOME,
# ANDROID_HOME and the keystore it set, one per line.
run() {
    local os=$1
    shift
    env -i PATH="$tmp/bin:$PATH" OSRS_HOST_OS="$os" "$@" "$BASH" -c '
        source scripts/android-env.sh 2>/dev/null || echo "rc=1"
        echo "JAVA_HOME=${JAVA_HOME:-}"
        echo "ANDROID_HOME=${ANDROID_HOME:-}"
        echo "KEYSTORE=${CARGO_APK_RELEASE_KEYSTORE:-}"'
}
# want <name> <line> <output>: the output holds that exact line.
want() {
    case $'\n'"$3"$'\n' in
        *$'\n'"$2"$'\n'*) ;;
        *) echo "FAIL $1: no line \"$2\" in:"$'\n'"$3" >&2; failed=1 ;;
    esac
}
# A JDK 17 (javac, javac.exe) and a JRE (no javac) at these folders.
jdk() { mkdir -p "$1/bin"; touch "$1/bin/javac" "$1/bin/javac.exe"; }
jre() { mkdir -p "$1/bin"; touch "$1/bin/java"; }

# Windows: LOCALAPPDATA as Windows spells it (C:\…, backslashes), a JRE in JAVA_HOME
# (as the Temurin JRE installer sets it): the JDK in Programs replaces it.
if command -v cygpath >/dev/null 2>&1; then
    w="$tmp/win"
    mkdir -p "$w/L/Android/Sdk/ndk/26.3.11579264" "$w/L/bankstander/signing"
    touch "$w/L/bankstander/signing/release.keystore"
    jdk "$w/L/Programs/jdk-17.0.21.1+2"
    jre "$w/jre-17"
    local_win=$(cygpath -w "$w/L")
    out=$(run Windows LOCALAPPDATA="$local_win" JAVA_HOME="$(cygpath -w "$w/jre-17")" HOME="$w/home")
    mixed=$(cygpath -m "$w/L")
    want "windows: the JDK replaces the JRE" "JAVA_HOME=$mixed/Programs/jdk-17.0.21.1+2" "$out"
    want "windows: SDK" "ANDROID_HOME=$mixed/Android/Sdk" "$out"
    want "windows: keystore" "KEYSTORE=$mixed/bankstander/signing/release.keystore" "$out"
    # A JDK already in JAVA_HOME stays.
    jdk "$w/own-jdk"
    out=$(run Windows LOCALAPPDATA="$local_win" JAVA_HOME="$w/own-jdk" HOME="$w/home")
    want "windows: a JDK in JAVA_HOME stays" "JAVA_HOME=$w/own-jdk" "$out"
else
    echo "(skipped the Windows case: no cygpath)"
fi

# macOS, a home folder with a space: the per-user JDK is found.
m="$tmp/mac home"
mkdir -p "$m/Library/Android/sdk/ndk/26.3.11579264"
jdk "$m/Library/Java/JavaVirtualMachines/temurin-17.jdk/Contents/Home"
out=$(run Darwin HOME="$m")
want "macos: JDK under a home with a space" "JAVA_HOME=$m/Library/Java/JavaVirtualMachines/temurin-17.jdk/Contents/Home" "$out"
want "macos: SDK" "ANDROID_HOME=$m/Library/Android/sdk" "$out"

# Linux: ANDROID_SDK_ROOT, a JDK in JAVA_HOME kept, the signing folder under XDG_DATA_HOME.
l="$tmp/linux"
mkdir -p "$l/sdk/ndk/26.3.11579264" "$l/data/bankstander/signing"
touch "$l/data/bankstander/signing/release.keystore"
jdk "$l/jdk"
out=$(run Linux HOME="$l/home" ANDROID_SDK_ROOT="$l/sdk" JAVA_HOME="$l/jdk" XDG_DATA_HOME="$l/data")
want "linux: SDK from ANDROID_SDK_ROOT" "ANDROID_HOME=$l/sdk" "$out"
want "linux: JAVA_HOME kept" "JAVA_HOME=$l/jdk" "$out"
want "linux: keystore" "KEYSTORE=$l/data/bankstander/signing/release.keystore" "$out"

# No NDK: nothing set, and it says so (return 1).
out=$(run Linux HOME="$tmp/none")
want "no NDK: returns 1" "rc=1" "$out"
want "no NDK: nothing set" "ANDROID_HOME=" "$out"

[ "$failed" = 0 ] || { echo "scripts/test-android-env.sh: FAILED" >&2; exit 1; }
echo "scripts/test-android-env.sh: android-env.sh's defaults OK"
