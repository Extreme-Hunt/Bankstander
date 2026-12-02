#!/usr/bin/env bash
# osrs-sync.sh — Sync OSRS menu entry swaps + preferences between game clients and working copies
# Requires: Termux + root su (Magisk/KernelSU) for the Android commands,
#           Git Bash on Windows for the PC commands (pull-pc / push-pc)

set -euo pipefail

# --- Config ---
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT_PATH="$SCRIPT_DIR/$(basename "${BASH_SOURCE[0]}")"

# Same layout on phone and PC, relative to this script:
#   current/       working copies (pull writes, push reads)
#   osrs_backups/  timestamped old versions, safe to prune
COPIES_DIR="$SCRIPT_DIR/current"
BACKUP_DIR="$SCRIPT_DIR/osrs_backups"

# Which account each client plays, from settings.txt next to this script (one
# key=value per line; other lines are left alone):
#   script.u0=<account id>   Android user 0 (the phone's main profile)
#   script.u10=<account id>  Android user 10 (a second profile), and so on for any uN
#   script.pc=<account id>   the PC client
# With none for this platform yet, the first command finds them and adds them.
SETTINGS="$SCRIPT_DIR/settings.txt"

# Android user N's account folders: $ANDROID_USERS/N/$ANDROID_GAME/<account id>
ANDROID_USERS="/data/user"
ANDROID_GAME="com.jagex.oldscape.android/files/Old School Runescape/users"

# The PC client syncs with the u0 copies (the same account as the phone's).
# Convert C:\...\Local to /c/.../Local in Git Bash so printed paths use
# one slash style (cp works either way).
PC_APPDATA="${LOCALAPPDATA:-}"
if [ -n "$PC_APPDATA" ] && command -v cygpath >/dev/null 2>&1; then
    PC_APPDATA="$(cygpath -u "$PC_APPDATA" 2>/dev/null || echo "$PC_APPDATA")"
fi
PC_USERS="$PC_APPDATA/Jagex/Old School Runescape/users"
PC_BASE=""

# The Android profiles synced (u0, u10, ...): the script.uN lines in settings.txt.
PROFILES=()

# Marker that identifies the shell function line added by `install`.
RC_MARKER="# added by osrs-sync.sh install"

# Files to sync — a missing file is reported as a warning.
SYNC_FILES=("entryswaps.dat" "entryswapsalt.dat" "preferences2.dat")

MISSING=0

# --- Helpers ---
timestamp() {
    date '+%Y%m%d_%H%M%S'
}

# Returns non-zero if the backup could not be made, so callers can skip
# overwriting the original. Never replaces an existing backup: a second
# backup within the same second gets a _2, _3, ... suffix.
backup_if_exists() {
    local file="$1"
    local dest_dir="$2"
    if [ -f "$file" ]; then
        mkdir -p "$dest_dir" || return 1
        local basename name ext stem backup n=1
        basename="$(basename "$file")"
        name="${basename%.*}"
        ext="${basename##*.}"
        stem="$dest_dir/${name}_$(timestamp)"
        backup="$stem.$ext"
        while [ -e "$backup" ]; do
            n=$((n + 1))
            backup="${stem}_$n.$ext"
        done
        cp "$file" "$backup" || return 1
        echo "  Backup: $backup"
    fi
}

# Files written into /data as root end up root-owned, which the app cannot
# read or write. Match the owner/group of the containing directory and
# restore the SELinux label.
fix_app_perms() {
    local dst="$1"
    case "$dst" in
        /data/*) ;;
        *) return 0 ;;
    esac

    local dst_dir owner
    dst_dir="$(dirname "$dst")"
    owner="$(stat -c '%u:%g' "$dst_dir" 2>/dev/null || true)"
    if [ -n "$owner" ]; then
        chown "$owner" "$dst" 2>/dev/null || echo "  Warning: chown failed on $dst"
    fi
    chmod 600 "$dst" 2>/dev/null || true
    if command -v restorecon >/dev/null 2>&1; then
        restorecon "$dst" 2>/dev/null || true
    fi
}

check_root() {
    if [ "$(id -u)" -ne 0 ]; then
        echo "Error: must run as root. Use: su -c \"\$PREFIX/bin/bash '$SCRIPT_PATH' $1\"  (or after install: osrs-sync $1)"
        exit 1
    fi
}

# PC commands are Windows-only: refuse on Android/Linux even if LOCALAPPDATA
# happens to be set.
check_pc() {
    case "${OSTYPE:-}" in
        msys*|cygwin*) ;;
        *)
            echo "Error: $1 is Windows-only (Git Bash): bash osrs-sync.sh $1"
            exit 1
            ;;
    esac
    if [ -z "${LOCALAPPDATA:-}" ]; then
        echo "Error: LOCALAPPDATA is not set, cannot locate the PC client"
        exit 1
    fi
}

# Never returns non-zero: a missing file or failed copy is counted and
# reported, but must not abort the rest of the run.
copy_file() {
    local src="$1"
    local dst="$2"
    local label="$3"
    local backup_dir="$4"
    local file
    file="$(basename "$src")"

    if [ ! -f "$src" ]; then
        echo "  Missing: $src"
        MISSING=$((MISSING + 1))
        return 0
    fi

    local dst_dir
    dst_dir="$(dirname "$dst")"
    if [ ! -d "$dst_dir" ]; then
        echo "  Missing target dir: $dst_dir"
        MISSING=$((MISSING + 1))
        return 0
    fi

    if ! backup_if_exists "$dst" "$backup_dir"; then
        echo "  FAILED to back up $dst, not overwriting it"
        MISSING=$((MISSING + 1))
        return 0
    fi
    if ! cp "$src" "$dst"; then
        echo "  FAILED to copy $file -> $label"
        MISSING=$((MISSING + 1))
        return 0
    fi
    fix_app_perms "$dst"
    echo "  Copied $file -> $label"
}

doc_name() {
    local profile="$1"
    local file="$2"
    local name="${file%.*}"
    local ext="${file##*.}"
    echo "${name}_${profile}.${ext}"
}

# settings.txt's lines without a CR (a file saved on Windows), "key=value"
# with the spaces around both taken off, comments left out.
setting_lines() {
    [ -f "$SETTINGS" ] || return 0
    tr -d '\r' < "$SETTINGS" | sed -n '/^[[:space:]]*#/d; s/^[[:space:]]*\([^=]*[^=[:space:]]\)[[:space:]]*=[[:space:]]*\(.*[^[:space:]]\)[[:space:]]*$/\1=\2/p'
}

# The first value of key $1 in settings.txt, or nothing.
setting() {
    setting_lines | awk -v k="$1" 'index($0, k "=") == 1 { print substr($0, length(k) + 2); exit }'
}

# Adds "$1=$2" to the end of settings.txt (making it if need be).
add_setting() {
    # Don't glue the line onto a last line that lacks a newline.
    if [ -s "$SETTINGS" ] && [ -n "$(tail -c1 "$SETTINGS" | tr -d '\r')" ]; then
        echo >> "$SETTINGS"
    fi
    printf '%s=%s\n' "$1" "$2" >> "$SETTINGS"
}

is_account_id() {
    case "$1" in
        ''|*[!0-9]*) return 1 ;;
    esac
}

# The account in users folder $1 played last (the newest preferences2.dat), or
# nothing when it has no account folder. Says so when there was a choice.
newest_account() {
    local dir id t best="" best_t=-1 n=0
    for dir in "$1"/*/; do
        id="$(basename "$dir")"
        is_account_id "$id" || continue
        n=$((n + 1))
        t="$(stat -c %Y "$dir/preferences2.dat" 2>/dev/null || stat -c %Y "$dir")"
        if [ "$t" -gt "$best_t" ]; then
            best="$id"
            best_t="$t"
        fi
    done
    if [ "$n" -gt 1 ]; then
        echo "  $n accounts in $1: took the one played last" >&2
    fi
    echo "$best"
}

# Fills PROFILES from the script.uN lines; on the first run (none yet), finds
# every Android user with the game and adds a line for each.
load_android() {
    local dir user id key added=0
    if [ -z "$(setting_lines | grep '^script\.u[0-9][0-9]*=' || true)" ]; then
        echo "No script.uN lines in $SETTINGS yet: looking for the game's accounts..."
        for dir in "$ANDROID_USERS"/*/"$ANDROID_GAME"; do
            [ -d "$dir" ] || continue
            user="${dir#"$ANDROID_USERS"/}"
            user="${user%%/*}"
            is_account_id "$user" || continue
            id="$(newest_account "$dir")"
            if [ -z "$id" ]; then
                echo "  u$user: no account yet (log in to the game once)"
                continue
            fi
            add_setting "script.u$user" "$id"
            echo "  Added script.u$user=$id"
            added=1
        done
        if [ "$added" -eq 1 ]; then
            echo "  (Edit settings.txt to sync another account; delete a line to leave that profile out.)"
        fi
    fi
    mapfile -t PROFILES < <(setting_lines | sed -n 's/^script\.\(u[0-9][0-9]*\)=.*/\1/p' | awk '!seen[$0]++')
    if [ "${#PROFILES[@]}" -eq 0 ]; then
        echo "Error: no Android user has the game with an account, and settings.txt names none (script.u0=<account id>)"
        exit 1
    fi
    for key in "${PROFILES[@]}"; do
        if ! is_account_id "$(setting "script.$key")"; then
            echo "Error: script.$key in $SETTINGS is not an account id (the digits of the game's users/<id> folder)"
            exit 1
        fi
    done
}

# Sets PC_BASE from script.pc; on the first run (no line yet), finds the PC
# client's account and adds it.
load_pc() {
    local id
    id="$(setting script.pc)"
    if [ -z "$id" ]; then
        echo "No script.pc line in $SETTINGS yet: looking for the PC client's account..."
        id="$(newest_account "$PC_USERS")"
        if [ -z "$id" ]; then
            echo "Error: no account in $PC_USERS (log in to the game once)"
            exit 1
        fi
        add_setting script.pc "$id"
        echo "  Added script.pc=$id (edit settings.txt to sync another account)"
    fi
    if ! is_account_id "$id"; then
        echo "Error: script.pc in $SETTINGS is not an account id (the digits of the game's users/<id> folder)"
        exit 1
    fi
    PC_BASE="$PC_USERS/$id"
}

# Android profile $1's account folder.
base_for() {
    echo "$ANDROID_USERS/${1#u}/$ANDROID_GAME/$(setting "script.$1")"
}

# Whether $1 is one of the synced profiles.
is_profile() {
    local p
    for p in "${PROFILES[@]}"; do
        [ "$p" = "$1" ] && return 0
    done
    return 1
}

# --- Commands ---
cmd_pull() {
    echo "Pulling OSRS files from the phone's clients (${PROFILES[*]}) to $COPIES_DIR..."
    mkdir -p "$COPIES_DIR"

    local profile base file src dst
    for profile in "${PROFILES[@]}"; do
        base="$(base_for "$profile")"
        echo "[$profile]"
        for file in "${SYNC_FILES[@]}"; do
            src="$base/$file"
            dst="$COPIES_DIR/$(doc_name "$profile" "$file")"
            copy_file "$src" "$dst" "current/" "$BACKUP_DIR/$profile"
        done
    done

    finish
}

# $1 = source profile for the working copies, or "each" to use each
# client's own copy.
push() {
    local source_profile="$1"
    local profile base file src dst from

    for profile in "${PROFILES[@]}"; do
        base="$(base_for "$profile")"
        if [ "$source_profile" = "each" ]; then
            from="$profile"
            echo "[$profile]"
        else
            from="$source_profile"
            echo "[$source_profile -> $profile client]"
        fi
        for file in "${SYNC_FILES[@]}"; do
            src="$COPIES_DIR/$(doc_name "$from" "$file")"
            dst="$base/$file"
            copy_file "$src" "$dst" "$profile client" "$BACKUP_DIR/$profile"
        done
    done

    finish
}

cmd_pull_pc() {
    echo "Pulling OSRS files from PC client to $COPIES_DIR as u0 copies..."
    mkdir -p "$COPIES_DIR"
    local file
    for file in "${SYNC_FILES[@]}"; do
        copy_file "$PC_BASE/$file" "$COPIES_DIR/$(doc_name u0 "$file")" "current/ (u0)" "$BACKUP_DIR/u0"
        # Also keep a timestamped snapshot of what the PC client had.
        if ! backup_if_exists "$PC_BASE/$file" "$BACKUP_DIR/pc"; then
            echo "  FAILED to snapshot $file into $BACKUP_DIR/pc"
            MISSING=$((MISSING + 1))
        fi
    done
    finish
}

cmd_push_pc() {
    echo "Pushing u0 copies from $COPIES_DIR to PC client..."
    local file
    for file in "${SYNC_FILES[@]}"; do
        copy_file "$COPIES_DIR/$(doc_name u0 "$file")" "$PC_BASE/$file" "PC client" "$BACKUP_DIR/pc"
    done
    finish
}

# Sorts the swap lists in current/ (every profile's) A-Z by name. Stable, so entries for the
# same name keep their relative order (the client may rely on it when no
# entry matches exactly). The first line is the format header and stays put.
cmd_sort() {
    echo "Sorting entry swaps in $COPIES_DIR A-Z..."
    local profile path tmp sorted=0
    for path in "$COPIES_DIR"/entryswaps_*.dat "$COPIES_DIR"/entryswapsalt_*.dat; do
        [ -f "$path" ] || continue
        sorted=$((sorted + 1))
        profile="$(basename "$path" .dat)"
        profile="${profile##*_}"
        # Fresh, uniquely named tmp file: a fixed name could be blocked by a
        # leftover file or directory, and a failed redirect isn't caught
        # reliably.
        if ! tmp="$(mktemp --suffix=.tmp "$path.XXXXXX")"; then
            echo "  FAILED to create a temp file for $(basename "$path"), left it unchanged"
            MISSING=$((MISSING + 1))
            continue
        fi
        # Strip CRs first so a CRLF file comes out as consistent LF, and
        # so lines holding only "\r" count as blank. Subshell with explicit
        # exits: set -e is ignored inside an `if` condition, and a group
        # would only report the last command's status.
        if ! (
            head -n 1 "$path" | tr -d '\r' || exit 1
            awk 'NR > 1' "$path" | tr -d '\r' | awk 'NF' | LC_ALL=C sort -s -f -t, -k1,1 || exit 1
        ) > "$tmp"; then
            rm -f "$tmp"
            echo "  FAILED to sort $(basename "$path"), left it unchanged"
            MISSING=$((MISSING + 1))
            continue
        fi
        if cmp -s "$path" "$tmp"; then
            rm -f "$tmp"
            echo "  Already sorted: $(basename "$path")"
            continue
        fi
        if ! backup_if_exists "$path" "$BACKUP_DIR/$profile"; then
            rm -f "$tmp"
            echo "  FAILED to back up $(basename "$path"), not sorting it"
            MISSING=$((MISSING + 1))
            continue
        fi
        if ! mv "$tmp" "$path"; then
            rm -f "$tmp"
            echo "  FAILED to write $(basename "$path")"
            MISSING=$((MISSING + 1))
            continue
        fi
        echo "  Sorted $(basename "$path")"
    done
    if [ "$sorted" -eq 0 ]; then
        echo "  Nothing to sort: no entry swaps in $COPIES_DIR (pull first)"
        MISSING=$((MISSING + 1))
    fi
    finish
}

# Adds an `osrs-sync` shell function that runs this script as root via su.
# A function rather than a PATH entry: shared storage is mounted noexec, so
# the script has to be run through bash. Re-running replaces the old line.
cmd_install() {
    case "${OSTYPE:-}" in
        linux-android*) ;;
        *)
            echo "Error: install is for Termux on Android"
            exit 1
            ;;
    esac
    if [ "$(id -u)" -eq 0 ]; then
        echo "Error: run install as your normal Termux user, not via su"
        exit 1
    fi
    command -v su >/dev/null 2>&1 || echo "Warning: su not found, the commands need a rooted phone (Magisk/KernelSU)"

    # su's root shell is Android's /system/bin/sh with the system PATH, so
    # Termux's bash has to be called by absolute path.
    local bash_path="${PREFIX:-}/bin/bash"
    if [ -z "${PREFIX:-}" ] || [ ! -x "$bash_path" ]; then
        echo "Error: Termux's bash not found at '$bash_path' (is \$PREFIX set?)"
        exit 1
    fi

    # Both paths are embedded in single quotes inside a double-quoted su -c
    # string, so these characters would break or be expanded. Spaces are fine.
    case "$SCRIPT_PATH$bash_path" in
        *[\'\"\$\`\\]*)
            echo "Error: the script's or bash's path contains a quote, \$, backtick or backslash:"
            echo "  $SCRIPT_PATH"
            echo "  $bash_path"
            echo "Move or rename the folder (spaces are fine) and run install again."
            exit 1
            ;;
    esac

    local line rc rcs=("$HOME/.bashrc")
    line="osrs-sync() { su -c \"'$bash_path' '$SCRIPT_PATH' \$*\"; }  $RC_MARKER"
    if [ -f "$HOME/.zshrc" ] || [[ "${SHELL:-}" == *zsh ]]; then
        rcs+=("$HOME/.zshrc")
    fi

    for rc in "${rcs[@]}"; do
        touch "$rc"
        if grep -qF "$RC_MARKER" "$rc"; then
            # Filter into a fresh, uniquely named tmp file so a stale or
            # blocking "$rc.tmp" can't feed old/empty content back.
            local tmp st=0
            if ! tmp="$(mktemp "$rc.XXXXXX")"; then
                echo "Error: could not create a temp file next to $rc, left it unchanged"
                exit 1
            fi
            # grep exits 1 when no lines remain; that's still a valid result.
            # Exit 2 (read/write error) means the tmp copy is incomplete.
            grep -vF "$RC_MARKER" "$rc" > "$tmp" || st=$?
            if [ "$st" -gt 1 ]; then
                rm -f "$tmp"
                echo "Error: could not rewrite $rc, left it unchanged"
                exit 1
            fi
            # Write back in place rather than mv, so a symlinked rc (dotfile
            # manager) and the file's permissions are preserved.
            if ! cat "$tmp" > "$rc"; then
                echo "Error: writing $rc failed; its original content (minus the old osrs-sync line) is kept in $tmp"
                exit 1
            fi
            rm -f "$tmp"
            echo "  Updated $rc"
        else
            echo "  Added to $rc"
        fi
        # Don't glue our line onto a last line that lacks a newline.
        if [ -s "$rc" ] && [ -n "$(tail -c1 "$rc")" ]; then
            echo >> "$rc"
        fi
        echo "$line" >> "$rc"
    done

    echo "Done. Open a new Termux session (or: source ~/.zshrc for zsh, source ~/.bashrc for bash), then run e.g.: osrs-sync pull"
}

cmd_status() {
    local profile base file path
    for profile in "${PROFILES[@]}"; do
        base="$(base_for "$profile")"
        echo "[$profile client]"
        if [ ! -d "$base" ]; then
            echo "  Profile dir not found: $base"
            MISSING=$((MISSING + 1))
            continue
        fi
        for file in "${SYNC_FILES[@]}"; do
            path="$base/$file"
            if [ -f "$path" ]; then
                echo "  present  $file  ($(stat -c '%s bytes, %y' "$path" 2>/dev/null | cut -d. -f1))"
            else
                echo "  MISSING  $file"
                MISSING=$((MISSING + 1))
            fi
        done
    done
    finish
}

# Exits non-zero when anything was missing or failed, so chains like
# `osrs-sync pull && osrs-sync push-u0` stop instead of pushing anyway.
finish() {
    if [ "$MISSING" -gt 0 ]; then
        echo "Done, with $MISSING missing or failed item(s)."
        exit 1
    fi
    echo "Done."
}

# --- Main ---
case "${1:-}" in
    pull)
        check_root "$1"
        load_android
        cmd_pull
        ;;
    push-both)
        check_root "$1"
        load_android
        echo "Pushing each working copy back to its own client..."
        push each
        ;;
    push-u[0-9]*)
        check_root "$1"
        load_android
        if ! is_profile "${1#push-}"; then
            echo "Error: ${1#push-} is not synced (settings.txt has: ${PROFILES[*]})"
            exit 1
        fi
        echo "Pushing ${1#push-}'s copies to every client..."
        push "${1#push-}"
        ;;
    status)
        check_root "$1"
        load_android
        cmd_status
        ;;
    install)
        cmd_install
        ;;
    sort)
        cmd_sort
        ;;
    pull-pc)
        check_pc "$1"
        load_pc
        cmd_pull_pc
        ;;
    push-pc)
        check_pc "$1"
        load_pc
        cmd_push_pc
        ;;
    *)
        echo "Usage: osrs-sync.sh <command>"
        echo ""
        echo "Android commands (root):"
        echo "  pull        Pull files from every profile's client to current/"
        echo "  push-both   Push each copy in current/ back to its own client"
        echo "  push-u0     Push user 0's copies to every client (push-u10: user 10's, ...)"
        echo "  status      Show which files exist in each client"
        echo ""
        echo "Android setup (normal Termux user, NOT via su):"
        echo "  install     Add an 'osrs-sync' command to ~/.bashrc / ~/.zshrc"
        echo ""
        echo "PC commands (Windows, Git Bash):"
        echo "  pull-pc     Pull files from the PC client to the u0 copies in current/ (+ snapshot in osrs_backups/pc)"
        echo "  push-pc     Push the u0 copies in current/ to the PC client"
        echo ""
        echo "Either platform (no root needed):"
        echo "  sort        Sort the entry swaps in current/ A-Z (every profile's)"
        echo ""
        echo "Synced files:"
        echo "  entryswaps.dat    — menu entry swaps"
        echo "  entryswapsalt.dat — alt/shift entry swaps"
        echo "  preferences2.dat  — bank tags, client preferences"
        echo ""
        echo "Accounts: settings.txt next to this script names each client's (script.u0=<account id>,"
        echo "  script.u10=..., script.pc=...); the first command on each platform finds and adds them."
        echo ""
        echo "Working copies live in current/ next to this script, suffixed per profile, e.g."
        echo "  current/entryswaps_u0.dat / current/entryswaps_u10.dat"
        echo ""
        echo "Backups go to osrs_backups/ next to this script and are never overwritten."
        echo "Close the game before pushing, or it will overwrite on exit."
        echo "Android: su -c \"\$PREFIX/bin/bash /full/path/osrs-sync.sh <command>\"  (or after install: osrs-sync <command>)"
        echo "         Shared storage is noexec, so ./osrs-sync.sh won't run there: always go through bash."
        echo "         If root can't see /storage/emulated/0, set Magisk > Settings > Mount Namespace Mode > Global."
        echo "PC:      bash osrs-sync.sh <command>"
        exit 1
        ;;
esac
