# The Android build env, for bash: Git Bash on Windows, or Linux and macOS. Source it,
# don't run it:
#
#   source scripts/android-env.sh
#
# A value already set wins (so any of them can be pointed elsewhere). When the NDK folder
# is missing it sets nothing and returns 1. Where it looks otherwise:
#
#   SDK   ANDROID_HOME, else ANDROID_SDK_ROOT, else Android Studio's default:
#         %LOCALAPPDATA%\Android\Sdk (Windows), ~/Library/Android/sdk (macOS),
#         ~/Android/Sdk (Linux)
#   NDK   ANDROID_NDK_ROOT, else ANDROID_NDK_HOME, else <SDK>/ndk/26.3.11579264
#   JDK   JAVA_HOME when it has javac, else a JDK 17: %LOCALAPPDATA%\Programs\jdk-17*
#         (Windows), /usr/libexec/java_home -v 17 or /Library/Java/JavaVirtualMachines
#         (macOS), /usr/lib/jvm (Linux)
#
# The release keystore and its password file stay outside the repo, in the app's own
# data folder: %LOCALAPPDATA%\bankstander\signing (Windows), ~/Library/Application
# Support/bankstander/signing (macOS), $XDG_DATA_HOME/bankstander/signing, else
# ~/.local/share/bankstander/signing (Linux). Back that folder up: a phone only takes an
# update signed with the same key.
#
# cargo-apk is pinned to 0.10.0 (its newest release, 2023-11-30; the repo is not archived
# or marked deprecated as of 2026-12-17, and xbuild is the way on if it ever is). Another
# version is named here, with the install command; build-apk.sh refuses it.
#
# OSRS_HOST_OS (Windows, Darwin or Linux) stands in for `uname -s` (to try another OS's
# defaults).

case "${OSRS_HOST_OS:-$(uname -s)}" in
    MINGW*|MSYS*|CYGWIN*|Windows*) _osrs_os=windows ;;
    Darwin*) _osrs_os=macos ;;
    *) _osrs_os=linux ;;
esac
# Windows spells LOCALAPPDATA with backslashes (C:\Users\…), which bash takes as escapes
# in a glob: with forward slashes (C:/Users/…) it works in globs and for Windows tools.
_osrs_local="${LOCALAPPDATA:-}"
_osrs_local="${_osrs_local//\\//}"
case "$_osrs_os" in
    windows)
        _osrs_sdk_default="$_osrs_local/Android/Sdk"
        _osrs_data="$_osrs_local"
        ;;
    macos)
        _osrs_sdk_default="$HOME/Library/Android/sdk"
        _osrs_data="$HOME/Library/Application Support"
        ;;
    *)
        _osrs_sdk_default="$HOME/Android/Sdk"
        case "${XDG_DATA_HOME:-}" in
            /*) _osrs_data="$XDG_DATA_HOME" ;;
            *) _osrs_data="$HOME/.local/share" ;;
        esac
        ;;
esac
_osrs_sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$_osrs_sdk_default}}"
_osrs_ndk="${ANDROID_NDK_ROOT:-${ANDROID_NDK_HOME:-$_osrs_sdk/ndk/26.3.11579264}}"
if [ ! -d "$_osrs_ndk" ]; then
    echo "android-env.sh: no NDK at $_osrs_ndk; nothing set" >&2
    unset _osrs_os _osrs_local _osrs_sdk_default _osrs_data _osrs_sdk _osrs_ndk
    return 1 2>/dev/null || exit 1
fi

export ANDROID_HOME="$_osrs_sdk"
export ANDROID_NDK_ROOT="$_osrs_ndk"
# A JDK: build.rs runs javac. A JAVA_HOME without one (a JRE, as Windows installers set
# it) is replaced too.
if [ -z "${JAVA_HOME:-}" ] || ! ls "$JAVA_HOME"/bin/javac* >/dev/null 2>&1; then
    # The first of its arguments that holds javac (each glob's folders, one per JDK 17).
    _osrs_first_jdk() {
        local j
        for j in "$@"; do
            if [ -n "$j" ] && ls "$j"/bin/javac* >/dev/null 2>&1; then
                printf '%s' "$j"
                return 0
            fi
        done
        return 1
    }
    case "$_osrs_os" in
        windows) _osrs_jdk="$(_osrs_first_jdk "$_osrs_local"/Programs/jdk-17*)" ;;
        macos)
            _osrs_jdk="$(_osrs_first_jdk "$(/usr/libexec/java_home -v 17 2>/dev/null || true)" \
                /Library/Java/JavaVirtualMachines/*17*/Contents/Home \
                "$HOME"/Library/Java/JavaVirtualMachines/*17*/Contents/Home)"
            ;;
        *) _osrs_jdk="$(_osrs_first_jdk /usr/lib/jvm/*17* /usr/lib64/jvm/*17* /usr/local/lib/jvm/*17*)" ;;
    esac
    unset -f _osrs_first_jdk
    if [ -n "$_osrs_jdk" ]; then
        export JAVA_HOME="$_osrs_jdk"
    else
        echo "android-env.sh: no JDK 17 found; set JAVA_HOME to one" >&2
    fi
    unset _osrs_jdk
fi
# Windows: the Android tools' own folder beside the SDK, not in the profile. Elsewhere
# their default (~/.android) stays.
if [ "$_osrs_os" = windows ]; then
    export ANDROID_USER_HOME="${ANDROID_USER_HOME:-$_osrs_local/Android/user-home}"
fi
unset ANDROID_SDK_HOME   # the old name of ANDROID_USER_HOME; set together, tools refuse

# The packaging tool, as pinned (build-apk.sh checks the same).
# Read whole first: a `grep -q` in a pipe may end it early (a SIGPIPE under pipefail).
_osrs_installed=$(cargo install --list 2>/dev/null || true)
if ! grep -x 'cargo-apk v0\.10\.0:' <<<"$_osrs_installed" >/dev/null; then
    echo "android-env.sh: cargo-apk 0.10.0 is not installed; cargo install cargo-apk --version 0.10.0 --locked" >&2
fi

_osrs_signing="$_osrs_data/bankstander/signing"
if [ -z "${CARGO_APK_RELEASE_KEYSTORE:-}" ] && [ -f "$_osrs_signing/release.keystore" ]; then
    export CARGO_APK_RELEASE_KEYSTORE="$_osrs_signing/release.keystore"
fi
if [ -z "${CARGO_APK_RELEASE_KEYSTORE_PASSWORD:-}" ] && [ -f "$_osrs_signing/release.password" ]; then
    CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$(cat "$_osrs_signing/release.password")"
    export CARGO_APK_RELEASE_KEYSTORE_PASSWORD
fi
unset _osrs_os _osrs_local _osrs_sdk_default _osrs_data _osrs_sdk _osrs_ndk _osrs_signing _osrs_installed
return 0 2>/dev/null || true
