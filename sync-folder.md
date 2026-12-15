# The sync folder

Syncs `entryswaps.dat` / `entryswapsalt.dat` (menu entry swaps) and `preferences2.dat` (bank tags, client preferences) between the game's Jagex accounts on the Android user profiles and the PC client.

**Use the Bankstander app** (see `README.md`): its Sync screen pulls and pushes these files for every Jagex account it finds.

## Folder layout

The whole folder is copied between PC and phone (on the phone: `Documents/bankstander/`). The PC copy is a git repo: leave the hidden `.git/` folder out when copying to the phone, and when bringing files back from the phone copy only `current/` (and `removed-accounts.txt`, if the accounts removed on the phone should stay removed on the PC, and `backup-retention.txt`, if the phone's Keep backups choice should apply on the PC), so an older `.git/` never replaces the PC's history.

Each Jagex account has its own folder, named `<place>-<account id>` (place `u0`, `u10` or `pc`), holding its files under the game's own names:

```
bankstander/
├── sync-folder.md
├── removed-accounts.txt   accounts removed from the app (one <place>-<id> per line)
├── backup-retention.txt   Keep backups choice (absent: keep every backup)
├── current/          working copies: pull writes, push reads
│   └── <place>-<id>/     entryswaps.dat  entryswapsalt.dat  preferences2.dat
│       └── synced.txt    sync record: file hashes after the last Pull, Push or Save to the game
└── osrs_backups/     timestamped old versions, safe to prune; Backups… restores them
    └── <place>-<id>/
```

## Paths

| Profile | Users folder (one `<account id>/` per account) |
|---------|-----------|
| u0 (personal) | `/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/` |
| u10 (work) | `/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/` |
| PC | `%localappdata%\Jagex\Old School Runescape\users\` |

## Notes

- On the phone the app needs root `su` (tested with KernelSU Next; Magisk also works); grant the root prompt
- A root command that doesn't answer ends the job after the su timeout, even when the root manager refuses the app's kill (KernelSU escalates the `su` process in place); the stuck shell is left to exit by itself
- Magisk: if root can't see files under `/storage/emulated/0`, set Magisk → Settings → Mount Namespace Mode → **Global**
- Backups are timestamped and never overwritten (a second backup in the same second gets a `_2`, `_3`, … suffix), stored in `osrs_backups/<place>-<id>/`; one is skipped when the newest backup of that file already holds the same bytes
- Backup names hold UTC, marked with a `Z` (`preferences2_20261025_013000Z.dat`), so clocks going back can't make a later backup sort as older; older names without the `Z` are local time and still read as such; the app shows every backup time in local time
- Keep backups (Sync screen): "Forever" (the default) deletes none; "The last N" (N at least 5, kept in `backup-retention.txt` in the sync folder) asks before deleting the backups beyond N, then Pull, Push, Save and Restore delete the oldest beyond N of each account and file they backed up; see `README.md`
- The Sync screen can also restore a backup set into an account's copy (Backups…), remove an account from the app (Remove…, kept in `removed-accounts.txt`, reversible) and delete an account's folders (Delete…); see `README.md`
- Close the game before pushing, or it will overwrite the files on exit (the app refuses to push while it runs)
- Pull never deletes copies: if a file is missing from an account's game folder, its old copy in `current/` stays
- Bank tags are local-only (stored in `preferences2.dat`), they do not sync between devices
