#!/usr/bin/env bash
# Makes `git commit` run scripts/check.sh --strict first: points git at the tracked hooks
# in scripts/hooks. The path is relative, so each worktree runs its own copy. Skip once
# with `git commit --no-verify`.
set -euo pipefail
cd "$(dirname "$0")/.."
git config core.hooksPath scripts/hooks
old="$(git rev-parse --git-common-dir)/hooks/pre-commit"
if [ -e "$old" ]; then
    echo "Note: $old is no longer run (core.hooksPath wins); delete it if it was ours."
fi
echo "git hooks: scripts/hooks (pre-commit runs scripts/check.sh --strict)"
