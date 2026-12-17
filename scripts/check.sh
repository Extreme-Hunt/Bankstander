#!/usr/bin/env bash
# The local checks (the repo has no remote, so no hosted CI): run them before committing,
# or let the pre-commit hook do it (scripts/install-hooks.sh).
#
#   clippy (warnings are errors) -> tests -> the root-script tests (when the staged change
#   touches rootfs.rs or rootshell.rs, or with --full) -> cargo deny -> cargo apk check
#
#   --strict   a skipped check (cargo-deny not installed, no Android NDK) fails the run.
#              Required before each fast-forward of main and each APK build.
#   --quick    no cargo deny or cargo apk check (the pre-commit hook); never says all passed
#   --full     the root-script tests always run (about 3 minutes; needs a POSIX sh)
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

step "cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

step "cargo test --workspace"
cargo test --workspace

if [ "$full" = 1 ] || git diff --cached --name-only | grep -qE '(^|/)(rootfs|rootshell)\.rs$'; then
    step "cargo test -p osrs-sync -- --ignored sh_"
    cargo test -p osrs-sync -- --ignored sh_
fi

if [ "$quick" = 1 ]; then
    printf '\nQuick checks passed (not run: cargo deny, cargo apk check).\n'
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
