# The sync folder

Syncs `entryswaps.dat` / `entryswapsalt.dat` (menu entry swaps) and `preferences2.dat` (bank tags, client preferences) between the game's Jagex accounts on the Android user profiles and the PC client.

**Use the Bankstander app** (see `README.md`): its Sync screen pulls and pushes these files for every Jagex account it finds.

## Folder layout

The whole folder is copied between PC and phone (on the phone: `Documents/bankstander/`). The PC copy is a git repo: leave the hidden `.git/` folder out when copying to the phone, and when bringing files back from the phone copy only `current/`, so an older `.git/` never replaces the PC's history.

Each Jagex account has its own folder, named `<place>-<account id>` (place `u0`, `u10` or `pc`), holding its files under the game's own names:

```
bankstander/
├── sync-folder.md
├── current/          working copies: pull writes, push reads
│   └── <place>-<id>/     entryswaps.dat  entryswapsalt.dat  preferences2.dat
└── osrs_backups/     timestamped old versions, safe to prune
    └── <place>-<id>/
```

## Paths

| Profile | Users folder (one `<account id>/` per account) |
|---------|-----------|
| u0 (personal) | `/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/` |
| u10 (work) | `/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/` |
| PC | `%localappdata%\Jagex\Old School Runescape\users\` |

## Notes

- On the phone the app needs root `su` (Magisk or KernelSU); grant the root prompt
- Magisk: if root can't see files under `/storage/emulated/0`, set Magisk → Settings → Mount Namespace Mode → **Global**
- Backups are timestamped and never overwritten (a second backup in the same second gets a `_2`, `_3`, … suffix), stored in `osrs_backups/<place>-<id>/`
- Close the game before pushing, or it will overwrite the files on exit (the app refuses to push while it runs)
- Pull never deletes copies: if a file is missing from an account's game folder, its old copy in `current/` stays
- Bank tags are local-only (stored in `preferences2.dat`), they do not sync between devices
