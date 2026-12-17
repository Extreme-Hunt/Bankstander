# The sync folder

The folder Bankstander keeps beside the game's own files: backups of `entryswaps.dat` / `entryswapsalt.dat` (menu entry swaps) and `preferences2.dat` (bank tags, client preferences) for each Jagex account on the Android user profiles and the PC client.

**Use the Bankstander app** (see `README.md`): it edits the game's own files for every Jagex account it finds, backs each file up before every save, and can copy one account's settings to others.

## Folder layout

The folder can be copied between PC and phone by hand (on the phone: `Documents/bankstander/`); the app itself never moves settings between them. The PC copy is a git repo: leave the hidden `.git/` folder out when copying to the phone, and when bringing files back from the phone copy only `osrs_backups/` and `current/` (and `settings.txt`, which holds both devices' settings, if the phone's removed accounts and Keep backups choice should apply on the PC), so an older `.git/` never replaces the PC's history.

Each Jagex account has its own folder, named `<place>-<account id>` (place `u0`, `u10` or `pc`), holding its files under the game's own names (the app reads and writes the game's own folders, under Paths below):

```
bankstander/
├── sync-folder.md
├── settings.txt      every setting: removed accounts, Keep backups, each device's own (see README.md)
├── current/          snapshots the app keeps in step with the game's files (not shown in the app)
│   └── <place>-<id>/     entryswaps.dat  entryswapsalt.dat  preferences2.dat
│       └── synced.txt    record: file hashes after the last Save or Copy settings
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
- Backups are timestamped and never overwritten (a second backup in the same second gets a `_2`, `_3`, … suffix), stored in `osrs_backups/<place>-<id>/`; the app's own snapshots in `current/` are never backed up, but edits saved into `current/<place>-<id>/` (a folder opened there with Open folder…) are: such a Save backs up what it overwrites, and whenever the app brings that account's snapshot in line (a Copy's refresh, a Save or Restore to the game) it first backs up a file that differs from what `synced.txt` says the last sync left there (listed in Backups like any other set). Before Save, Copy settings or Restore writes to an account's game folder, all of its game files are backed up as one set (a snapshot; a file it lacks is left out), unless the newest set holds exactly those files with the same bytes; "Back up now" always makes one
- Backup names hold UTC, marked with a `Z` (`preferences2_20261025_013000Z.dat`), so clocks going back can't make a later backup sort as older; a file named otherwise is not a backup (not listed, restored or deleted; one without the `Z` is from an earlier build, in local time: delete it, or rename it with its UTC time and a `Z`); the app shows every backup time in local time
- Keep backups (Settings): "Forever" (the default) deletes none; "Custom" (N at least 5, kept in `settings.txt` in this folder) asks before deleting the backups beyond N, then Save, Copy settings and Restore delete the oldest beyond N of each account and file they backed up; see `README.md`
- An account's card menu can also back up its game files at once (Back up now), restore the ticked files of a backup set into the game (Backups…), copy its settings to other accounts, remove the account from the list (Remove from list, kept in `settings.txt`, reversible) and delete an account's folders (Delete…); see `README.md`
- Close the game before saving, or it will overwrite the files on exit (the app refuses to save, copy or restore while it runs)
- A snapshot is never deleted by a save: if a file is missing from an account's game folder, its old copy in `current/` stays
- Bank tags are local-only (stored in `preferences2.dat`); the app does not sync them between devices, only copies them between accounts on the same device when you ask
- This folder holds account names and bank tags, and any app with storage access can read and change it; a changed copy is still format- and version-checked before the app writes it into the game
