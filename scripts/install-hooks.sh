#!/usr/bin/env bash
# Opt-in: makes `git commit` run scripts/check.sh first. Skip once with `git commit --no-verify`.
set -euo pipefail
cd "$(dirname "$0")/.."
hook="$(git rev-parse --git-path hooks)/pre-commit"
if [ -e "$hook" ] && ! grep -qxF '# Installed by scripts/install-hooks.sh' "$hook"; then
    echo "$hook already exists and is not ours; not overwriting it." >&2
    exit 1
fi
mkdir -p "$(dirname "$hook")"
cat > "$hook" <<'H'
#!/usr/bin/env bash
# Installed by scripts/install-hooks.sh
exec "$(git rev-parse --show-toplevel)/scripts/check.sh"
H
chmod +x "$hook"
echo "Installed $hook"
