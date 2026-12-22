# The sync folder

The folder Bankstander keeps beside the game's own files: backups of `entryswaps.dat` / `entryswapsalt.dat` (menu entry swaps) and `preferences2.dat` (bank tags, client preferences) for each Jagex account on the Android user profiles and the PC client.

**Use the Bankstander app** (see `README.md`): it edits the game's own files for every Jagex account it finds, backs each file up before every save, and can copy one account's settings to others.

## Folder layout

The folder can be copied between PC and phone by hand (on the phone: `Documents/bankstander/`); the app itself never moves settings between them. The PC copy is a git repo: leave the hidden `.git/` folder out when copying to the phone. When bringing files back from the phone, copy only the phone's own accounts: `current/u0-*/`, `current/u10-*/`, `osrs_backups/u0-*/` and `osrs_backups/u10-*/`. Don't copy back `current/pc-*/` (the phone's are older, with their `synced.txt`), `.git/`, or `settings.txt` as a whole (it holds both devices' settings, and the phone's copy has the PC's as they were when it was copied): to bring the phone's removed accounts or Keep backups choice across, copy those lines (`removed_account=…`, `keep_backups=…`) into the PC's `settings.txt` by hand.

Each Jagex account has its own folder, named `<place>-<account id>` (place `u0`, `u10` or `pc`), holding its files under the game's own names (the app reads and writes the game's own folders, under Paths below):

```
bankstander/
├── sync-folder.md
├── settings.txt      every setting: removed accounts, Keep backups, each device's own (see README.md)
├── current/          snapshots the app keeps in step with the game's files (not shown in the app)
│   └── <place>-<id>/     entryswaps.dat  entryswapsalt.dat  preferences2.dat
│       └── synced.txt    record: file hashes after the last Save, Restore or Copy settings
└── osrs_backups/     timestamped old versions, safe to prune; Backups… restores them
    └── <place>-<id>/
        └── <YYYY-MM-DD_HH-MM-SSZ>[_N]/   one backup set: entryswaps.dat  entryswapsalt.dat  preferences2.dat (those it backed up)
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
- Backups are timestamped and never overwritten: each set is one folder in `osrs_backups/<place>-<id>/` named for its second in UTC (`2026-10-25_01-30-00Z/`; a second set in the same second gets a `_2`, `_3`, … suffix), holding its files under the game's own names. A set is written into a hidden `.<name>.osrs-tmp/` folder and renamed in one step, so it is there whole or not at all (it is marked complete with an empty `.complete` file in the same step, and records what made it with an empty `.origin-<token>` file made just before the mark, in the same root command: `save`, `back-up-now`, `copy-from-<place>-<id>` or `restore-<YYYY-MM-DD_HH-MM-SSZ>` of the restored set; Backups lists it, from the listing it already reads; a set made before this has none and shows no reason; one left by a crash is ignored until a later backup of that account finishes it, keeping its origin, when it is marked complete, or removes it; Keep backups and Delete… remove both marks with their set); the app's own snapshots in `current/` are never backed up, but changes saved into `current/<place>-<id>/` (a folder opened there with Open folder…) are: such a Save backs up what it overwrites, and whenever the app brings that account's snapshot in line (a Copy's refresh, a Save or Restore to the game) it first backs up a file that differs from what `synced.txt` says the last sync left there (listed in Backups like any other set). Before Save, Copy settings or Restore writes to an account's game folder, all of its game files are backed up as one set (a snapshot; a file it lacks is left out), unless the newest set holds exactly those files with the same bytes; "Back up now" makes one on the same rule (none when nothing changed, and it says so). A PC client account's folder opened with Open folder… is that account, saved with its snapshot; a folder in `osrs_backups/` is never opened (restore a backup from Backups… instead). A damaged `synced.txt` is moved aside once as `synced.txt.damaged` and a new record started
- Set folder names hold UTC, marked with a `Z`, so clocks going back can't make a later backup sort as older; anything else in an account's backups folder is not a backup (not listed, restored, pruned or deleted: Delete… removes only the set folders' game files and marks (a set folder holding anything else stays) and the sets' hidden temporary folders, and the account's folder only once nothing else is in it), including the single-file backups of earlier builds (`preferences2_20261025_013000Z.dat`): to list one again, move it into a set folder named for its time and give it the game's name (`preferences2_20261025_013000Z.dat` → `2026-10-25_01-30-00Z/preferences2.dat`); the app shows every backup time in local time
- Keep backups (Settings): "Forever" (the default) deletes none; "Custom" (N at least 5, kept in `settings.txt` in this folder) asks before deleting the backups beyond N, then Save, Copy settings, Restore and Back up now delete the oldest backups beyond N of each account they backed up. A backup is a set (the files one operation backed up together), kept or deleted whole; see `README.md`
- An account's card menu can also back up its game files at once (Back up now), restore the ticked files of a backup set into the game (Backups…), copy its settings to other accounts, remove the account from the list (Remove from list, kept in `settings.txt`, reversible) and delete an account's folders (Delete…); see `README.md`
- Close the game before saving, or it will overwrite the files on exit (the app refuses to save, copy or restore while it runs)
- A snapshot is never deleted by a save: if a file is missing from an account's game folder, its old copy in `current/` stays
- Bank tags are local-only (stored in `preferences2.dat`); the app does not sync them between devices, only copies them between accounts on the same device when you ask
- This folder holds account names and bank tags, and any app with storage access can read and change it; a changed copy is still format- and version-checked before the app writes it into the game
