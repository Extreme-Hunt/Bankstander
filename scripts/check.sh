#!/usr/bin/env bash
# The local checks (the repo has no remote, so no hosted CI): run them before committing,
# or let the pre-commit hook do it (scripts/install-hooks.sh).
#
#   clippy (warnings are errors) -> tests -> cargo deny -> cargo apk check (Android env only)
#
# rustfmt is not a gate: the tree is not rustfmt-formatted.
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n==> %s\n' "$*"; }

step "cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

step "cargo test --workspace"
cargo test --workspace

if command -v cargo-deny >/dev/null 2>&1; then
    step "cargo deny check"
    cargo deny check
else
    echo "(skipped cargo deny check: cargo-deny is not installed; cargo install cargo-deny)"
fi

# The Android env is the one the README's "Build (per shell)" sets up.
if [ -n "${ANDROID_NDK_ROOT:-}" ]; then
    step "cargo apk check -p bankstander-android"
    cargo apk check -p bankstander-android
else
    echo "(skipped cargo apk check: ANDROID_NDK_ROOT is not set; see README, Android > Build)"
fi

printf '\nAll checks passed.\n'
