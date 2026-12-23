#!/usr/bin/env bash
# The checks: run them before committing, or let the pre-commit hook do it
# (scripts/install-hooks.sh). CI (.github/workflows/ci.yml) runs --strict on Linux.
#
#   the scripts' own tests (test-check.sh, test-android-env.sh) -> clippy (warnings are errors) -> tests
#   -> the root-script tests (with --strict or --full, or when the staged change touches
#   rootfs.rs or rootshell.rs; they need a POSIX sh) -> cargo deny -> cargo apk check
#
#   --strict   the root-script tests always run, and a skipped check (no POSIX sh,
#              cargo-deny not installed, no Android NDK) fails the run. Required before
#              each fast-forward of main and each APK build.
#   --quick    no cargo deny or cargo apk check (the pre-commit hook); never says all passed
#   --full     the root-script tests always run (about 3 minutes)
#
# CARGO_DENY=false skips cargo deny. The Android env comes from scripts/android-env.sh when
# ANDROID_NDK_ROOT isn't set. rustfmt is not a gate: the tree is not rustfmt-formatted.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
    echo "usage: scripts/check.sh [--strict | --quick] [--full]"
    echo "  Run scripts/check.sh --strict before each fast-forward of main and each APK build."
}
strict=0 full=0 quick=0
for arg in "$@"; do
    case "$arg" in
        --strict) strict=1 ;;
        --quick) quick=1 ;;
        --full) full=1 ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
[ "$strict$quick" != 11 ] || { usage >&2; exit 2; }

step() { printf '\n==> %s\n' "$*"; }
skipped=()
skip() { skipped+=("$1"); echo "(skipped $1: $2)"; }

# test-check.sh runs this script with a stand-in cargo; it sets OSRS_CHECK_SELFTEST.
if [ -z "${OSRS_CHECK_SELFTEST:-}" ]; then
    step "scripts/test-check.sh"
    bash scripts/test-check.sh
    step "scripts/test-android-env.sh"
    bash scripts/test-android-env.sh
fi

step "cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

step "cargo test --workspace"
cargo test --workspace

# The shells the root-script tests run in (as rootfs.rs's test_shells picks them).
has_test_shell() {
    local s
    for s in ${OSRS_TEST_SHELLS:-sh dash}; do
        command -v "$s" >/dev/null 2>&1 && return 0
    done
    return 1
}
# The staged names are read whole first: a `grep -q` in a pipe may end it early (a
# SIGPIPE, a failure under pipefail).
staged=$(git diff --cached --name-only 2>/dev/null || true)
if [ "$strict$full" != 00 ] || grep -E '(^|/)(rootfs|rootshell)\.rs$' <<<"$staged" >/dev/null; then
    if has_test_shell; then
        step "cargo test -p osrs-sync -- --ignored sh_"
        cargo test -p osrs-sync -- --ignored sh_
    else
        skip "root-script tests" "no POSIX sh on the PATH (sh or dash, or OSRS_TEST_SHELLS)"
    fi
else
    skip "root-script tests" "nothing staged touches rootfs.rs or rootshell.rs; --strict or --full runs them"
fi

if [ "$quick" = 1 ]; then
    list=$( (IFS=,; echo "${skipped[*]:-}") | sed 's/,/, /g')
    printf '\nQuick checks passed (not run: %scargo deny, cargo apk check).\n' "${list:+$list, }"
    printf 'Run scripts/check.sh --strict before each fast-forward of main and each APK build.\n'
    exit 0
fi

if [ "${CARGO_DENY:-}" = false ]; then
    skip "cargo deny" "CARGO_DENY=false"
elif command -v cargo-deny >/dev/null 2>&1; then
    step "cargo deny check"
    cargo deny check
else
    skip "cargo deny" "cargo-deny is not installed; cargo install cargo-deny"
fi

if [ -z "${ANDROID_NDK_ROOT:-}" ]; then
    # shellcheck source=android-env.sh
    source scripts/android-env.sh 2>/dev/null || true
fi
if [ -n "${ANDROID_NDK_ROOT:-}" ]; then
    step "cargo apk check -p bankstander-android"
    cargo apk check -p bankstander-android
else
    skip "cargo apk check" "no Android NDK; see README, Android > Build"
fi

if [ ${#skipped[@]} -eq 0 ]; then
    printf '\nAll checks passed.\n'
    exit 0
fi
list=$(IFS=,; echo "${skipped[*]}" | sed 's/,/, /g')
if [ "$strict" = 1 ]; then
    printf '\nFAILED (--strict): skipped %s.\n' "$list" >&2
    exit 1
fi
printf '\nChecks passed (skipped: %s)\n' "$list"
