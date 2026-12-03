# bankstander: one entry per Jagex account (design)

**Date:** 2026-12-03 · **Status:** approved by the user 2026-12-03 ("Yes") · Supersedes the profile labels in
the theme spec's Addendum 5 (that note, "settings apply to every account on the profile", was
wrong).

## Why

The user logged in with a second Jagex account on u0 and found no swaps, no bank tags and no
hidden ground items. After logging back in with the main account, everything was back. The
game keeps all three files per account, in
`…/Old School Runescape/users/<account id>/`. The app opens one account folder per
profile, so every other account is invisible to the app. The user chose approach **A**: find
every account and let the user choose what to edit and where to copy.

## Approaches considered

- **A. Discover all accounts (chosen).** List every `users/<id>/` folder on u0, u10 and PC.
  The editor opens any of them, and Push copies one account's files to the accounts the user
  ticks.
- **B. One configurable account per profile.** This is a smaller change, but it still allows
  only one account per profile, and two accounts on the same profile can't be edited side by
  side.

## Goals

- **Show every account.** Every account folder found on the phone's profiles (u0, u10) and on
  the PC client is listed and can be edited.
- **Copy freely.** Copy from any account to any set of accounts, including making them all the
  same.
- **Readable names.** Each account is shown by name, not by its id.

## Non-goals

- Creating an account folder that the game hasn't made. The user has to log in with that
  account at least once on that profile.
- Merging two accounts' swaps or tags. Copying stays whole-file, as today.

## Anti-goals

- Writing into a folder the game doesn't use.
- Overwriting an account's files without a backup.
- Mixing up which `current/` copy belongs to which account.

## Design

- **Account.** An account is `(where, id)`, where `where` is u0, u10 or PC. It's found by
  listing the `users/` root on each side.
  - **Which folders count.** A folder counts if it has at least one of `entryswaps.dat`,
    `entryswapsalt.dat` or `preferences2.dat`.
  - **Fs support.** `Fs` gains `list_dir`. RootFs runs it through `su`, as the other root
    commands do, and it is tested with MemFs.
- **Name.**
  - **Source.** The name comes from that folder's `preferences2.dat` string at key `0x0234`.
    It is probably the character or display name. This is **unverified**, and the first pull after this change
    shows it.
  - **Fallbacks.** If there is no name, the app shows `…` followed by the last 4 digits of the
    id.
  - **Duplicate names.** If two different ids have the same name, the last 4 digits are added
    to both.
  - **Same account, different place.** The same id on u0 and PC is the same account and gets
    the same name, labelled by where it is: "Test Main · u0" and "Test Main · PC".
- **Working copies.**
  - **Layout.** Every account, including all PC accounts, gets its own folders:
    `current/<where>-<id>/<file name>` and `osrs_backups/<where>-<id>/`.
  - **Missing files.** When a found account lacks one of the three files (for example, an alt
    that never saved swaps), the file is reported as a neutral "skipped" line, not a failure.
- **Pull.** Pull copies every discovered account to its own `current/` folder. Results lines
  read "Test Main · u0: entryswaps.dat -> current/".
- **Push.**
  - **Choosing.** The user picks a source, one account's working copies, and ticks the target
    accounts.
  - **Presets.** Two presets are offered: "each to itself", which is today's "Push each", and
    "this account to all".
  - **Confirming.** The confirm dialog lists every target account and file.
  - **Safety.** The rule "refused while the game runs" is unchanged. Targets are only
    discovered folders, so the app never creates `users/<id>`.
  - **PC (Windows).** The same push dialog is used on the PC. The PC's users root is discovered
    the same way, replacing the single PC account folder.
- **Editor.** "Open for editing" lists every account's game folder and its `current/` copy.
  The status table and the game-running guard work per account.
- **Experimental flags and the tag features** are per file and don't change.

## Left to the builder

- The exact widget for picking targets. It must be a checkbox list using `ui::widgets` and
  must fit 360 px.
- How the name is read cheaply. Parsing `preferences2` is fine, because the files are small.

## Verification

- **Tests.** Unit tests use MemFs with three accounts: two on u0 and one on u10, plus PC with
  the same id as u0. They cover:
  - discovery
  - naming and its fallbacks
  - each account mapping to its own folders
  - pull and push to the ticked targets
  - refusing a target that isn't a discovered folder
- **Layout test.** The layout test is extended with 4 accounts and long names.
- **On the phone (user).**
  1. Pull. Both u0 accounts show with their names.
  2. Edit the alt account's swaps, then push to the alt only.
  3. Log in as the alt and check that the change is there and that the main account is
     unchanged.

## Addendum (2026-12-03): keep each account's own name on push

**Verified by the user on the phone:** `preferences2.dat` key `0x0234` is the Jagex account name.

The user noted two things about pushing one account's `preferences2.dat` to another:
- **The game doesn't care.** The game rewrites the name at the next login, and the old tool always did this.
- **The editor's labels would be wrong.** The editor reads that name for its labels, so after the push the target would be labelled with the source's name.

**Rule:**
- **Pushing to another account:** when `preferences2.dat` is pushed from one account to a different account, the bytes written keep the **target's** own key-`0x0234` value. The raw cp1252 bytes are copied unchanged, including the non-breaking space. Every other byte is the source's.
- **When the target has no name to keep:** if the target has no `preferences2.dat` (the file is created) or no name in it, the value is written as an empty string. The label then shows "… 1234" until that account logs in.
- **Each to itself:** "Each to itself" and same-account pushes don't change the name.
- **No parse:** if the source file can't be parsed, the push of that file fails for that target, with a report line. It is never written half-changed.
- **Confirm screen:** the note "may show as <name> until they next log in" is removed.

## Addendum (2026-12-03): delete an account folder

**User decisions (2026-12-03):**
- **Delete:** "Really delete it". The user can delete a game account folder for good. The alternatives they were shown and declined: hide the account in the app, or move its files to `osrs_backups/` as a reset.

### Delete an account folder

**Where:** the Sync screen. Each discovered account row gets "Delete…". It is styled as a destructive action and kept apart from Open, so it can't be tapped by mistake.

**Confirm (my call on the shape):** a dialog titled "Delete <display name>'s game folder?". It shows:
- the full path
- the files that will be deleted
- the warning "This can't be undone. The game makes a new folder with default settings the next time this account logs in here."
- the note "Your copy in current/ and the backups are kept."

The red "Delete for good" button is enabled only after the user ticks "I understand this can't be undone". "Cancel" is the default.

**What it does:** it removes `users/<id>/` and everything in it.
- **How it runs:** on the phone it runs through su as `rm -rf -- '<path>'`, quoted with `sh_quote`. On the PC it uses `remove_dir_all`. Then accounts are discovered again.
- **What is kept:** the `current/<key>/` working copy and `osrs_backups/<key>/`.
- **Undoing it:** after the account logs in again and the game recreates the folder, the user can push the kept copy back.

**Refused, and nothing deleted, when:**
- the game for that place is running (the same guard as push)
- the account is not in the latest `discover()`
- the path is not exactly `<users root>/<decimal id>`
- the account is open in the editor with unsaved changes (the user must Save or Discard first)

If the account is open with no unsaved changes, the editor closes it first.

**Report:** a Results line "<display name>: deleted users/<id>/", or the reason it was refused.

### Verification

- **Tests (MemFs):**
  - delete removes only that folder
  - delete is refused for each case above
  - the RootFs delete script quotes the path
- **Harness tests:**
  - "Delete…" needs the tick before the button enables
  - Cancel deletes nothing
  - the account disappears from the list after delete
  - the layout test still passes at all three sizes
- **On the phone (user):**
  - pull/push still work for the main accounts
