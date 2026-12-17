#!/usr/bin/env bash
# Tests scripts/check.sh's choices (which steps run, what the summary says) with a stand-in
# cargo, git and cargo-deny: nothing is built. scripts/check.sh runs it first.
#
#   bash scripts/test-check.sh
set -euo pipefail
unset OSRS_TEST_SHELLS
cd "$(dirname "$0")/.."

stubs=$(mktemp -d)
trap 'rm -rf "$stubs"' EXIT
log="$stubs/cargo.log"

# The tools check.sh uses, from this PATH, each through a wrapper in $stubs/bin; sh only
# in $stubs/sh (the PATH has it or not).
mkdir -p "$stubs/bin" "$stubs/sh"
for t in dirname grep sed; do
    printf '#!/bin/bash\nexec %q "$@"\n' "$(command -v "$t")" > "$stubs/bin/$t"
done
printf '#!/bin/bash\nexec %q "$@"\n' "$(command -v sh)" > "$stubs/sh/sh"
printf '#!/bin/bash\necho "$*" >> %q\n' "$log" > "$stubs/bin/cargo"
printf '#!/bin/bash\nexit 0\n' > "$stubs/bin/cargo-deny"
# git diff --cached --name-only: what STAGED names.
printf '#!/bin/bash\nprintf "%%s" "${STAGED:-}"\n' > "$stubs/bin/git"
chmod +x "$stubs"/bin/* "$stubs"/sh/*

failed=0
# check <name> <expected exit> <PATH> <STAGED> <check.sh args...>: runs check.sh, keeps
# its output in $out and the cargo commands it ran in $ran.
check() {
    local name=$1 want=$2 path=$3 staged=$4 got=0
    shift 4
    : > "$log"
    out=$(PATH="$path" STAGED="$staged" ANDROID_NDK_ROOT=/ndk CARGO_DENY= OSRS_CHECK_SELFTEST=1 \
        "$BASH" scripts/check.sh "$@" 2>&1) || got=$?
    ran=$(cat "$log")
    if [ "$got" != "$want" ]; then
        echo "FAIL $name: exit $got, wanted $want"$'\n'"$out" >&2
        failed=1
    fi
}
expect() { # expect <name> <yes|no> <text> <in>
    local hit=no
    case "$4" in *"$3"*) hit=yes ;; esac
    [ "$hit" = "$2" ] || { echo "FAIL $1: \"$3\" $( [ "$2" = yes ] && echo missing || echo present )"$'\n'"$4" >&2; failed=1; }
}
sh_run="test -p osrs-sync -- --ignored sh_"
with_sh="$stubs/bin:$stubs/sh"
no_sh="$stubs/bin"

check "strict" 0 "$with_sh" ""  --strict
expect "strict runs the root-script tests" yes "$sh_run" "$ran"
expect "strict all passed" yes "All checks passed." "$out"

check "strict, no sh" 1 "$no_sh" "" --strict
expect "strict, no sh: not run" no "$sh_run" "$ran"
expect "strict, no sh: named" yes "FAILED (--strict): skipped root-script tests" "$out"

check "default, nothing staged" 0 "$with_sh" ""
expect "default, nothing staged: not run" no "$sh_run" "$ran"
expect "default, nothing staged: named" yes "Checks passed (skipped: root-script tests)" "$out"

check "default, rootfs.rs staged" 0 "$with_sh" "crates/osrs-sync/src/rootfs.rs"
expect "default, rootfs.rs staged: run" yes "$sh_run" "$ran"
expect "default, rootfs.rs staged: all passed" yes "All checks passed." "$out"

check "full" 0 "$with_sh" "" --full
expect "full: run" yes "$sh_run" "$ran"

check "quick, nothing staged" 0 "$with_sh" "" --quick
expect "quick, nothing staged: not run" no "$sh_run" "$ran"
expect "quick, nothing staged: named" yes "not run: root-script tests, cargo deny, cargo apk check" "$out"

check "quick, rootshell.rs staged" 0 "$with_sh" "crates/osrs-sync/src/rootshell.rs" --quick
expect "quick, rootshell.rs staged: run" yes "$sh_run" "$ran"
expect "quick, rootshell.rs staged: named" yes "not run: cargo deny, cargo apk check" "$out"

[ "$failed" = 0 ] || { echo "scripts/test-check.sh: FAILED" >&2; exit 1; }
echo "scripts/test-check.sh: check.sh's choices OK"
