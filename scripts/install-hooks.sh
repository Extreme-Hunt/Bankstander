#!/usr/bin/env bash
# Makes `git commit` run the quick gate (scripts/check.sh --quick) first: points git at the
# tracked hooks in scripts/hooks. The setting is repo-wide (.git/config: the main checkout
# and every worktree); the path is relative, so each worktree runs its own copy, and a
# branch without scripts/hooks runs no hook. Skip once with `git commit --no-verify`.
# The full gate, scripts/check.sh --strict, is still required before each fast-forward of
# main and each APK build.
set -euo pipefail
cd "$(dirname "$0")/.."
git config core.hooksPath scripts/hooks
old="$(git rev-parse --git-common-dir)/hooks/pre-commit"
if [ -e "$old" ]; then
    echo "Note: $old is no longer run (core.hooksPath wins); delete it if it was ours."
fi
echo "git hooks: scripts/hooks, for the main checkout and every worktree (a branch without"
echo "scripts/hooks runs none). pre-commit runs scripts/check.sh --quick; run"
echo "scripts/check.sh --strict before each fast-forward of main and each APK build."
