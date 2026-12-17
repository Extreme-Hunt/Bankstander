# The Android build env, for Git Bash on Windows. Source it, don't run it:
#
#   source scripts/android-env.sh
#
# A value already set wins (so any of them can be pointed elsewhere). When the NDK folder
# is missing it sets nothing and returns 1. The release keystore and its password file
# stay outside the repo, in %LOCALAPPDATA%\bankstander\signing (back that folder up: a
# phone only takes an update signed with the same key).

_osrs_local="${LOCALAPPDATA:-}"
_osrs_sdk="${ANDROID_HOME:-$_osrs_local/Android/Sdk}"
_osrs_ndk="${ANDROID_NDK_ROOT:-$_osrs_sdk/ndk/26.3.11579264}"
if [ ! -d "$_osrs_ndk" ]; then
    echo "android-env.sh: no NDK at $_osrs_ndk; nothing set" >&2
    unset _osrs_local _osrs_sdk _osrs_ndk
    return 1 2>/dev/null || exit 1
fi

export ANDROID_HOME="$_osrs_sdk"
export ANDROID_NDK_ROOT="$_osrs_ndk"
# A JDK: build.rs runs javac. A JAVA_HOME without one (a JRE, as Windows installers set
# it) is replaced too.
if [ -z "${JAVA_HOME:-}" ] || ! ls "$JAVA_HOME"/bin/javac* >/dev/null 2>&1; then
    export JAVA_HOME="$_osrs_local/Programs/jdk-17.0.21.1+2"
    [ -d "$JAVA_HOME" ] || echo "android-env.sh: no JDK at $JAVA_HOME; set JAVA_HOME to one" >&2
fi
export ANDROID_USER_HOME="${ANDROID_USER_HOME:-$_osrs_local/Android/user-home}"
unset ANDROID_SDK_HOME   # the old name of ANDROID_USER_HOME; set together, tools refuse

_osrs_signing="$_osrs_local/bankstander/signing"
if [ -z "${CARGO_APK_RELEASE_KEYSTORE:-}" ] && [ -f "$_osrs_signing/release.keystore" ]; then
    export CARGO_APK_RELEASE_KEYSTORE="$_osrs_signing/release.keystore"
fi
if [ -z "${CARGO_APK_RELEASE_KEYSTORE_PASSWORD:-}" ] && [ -f "$_osrs_signing/release.password" ]; then
    CARGO_APK_RELEASE_KEYSTORE_PASSWORD="$(cat "$_osrs_signing/release.password")"
    export CARGO_APK_RELEASE_KEYSTORE_PASSWORD
fi
unset _osrs_local _osrs_sdk _osrs_ndk _osrs_signing
return 0 2>/dev/null || true
