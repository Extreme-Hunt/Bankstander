# Plan: one settings file in the sync folder

Brief: `.superpowers/sdd/2026-12-17-settings-unify/brief.md` (user-approved design).

## File format

`<sync folder>/settings.txt`, UTF-8, one `key=value` per line. Lines starting with `#`,
lines without `=` and keys this build doesn't read are kept, as they are and in order,
when the file is written again. A known key with a bad value reads as its default and
nothing else changes. A key may repeat (a list): `removed_account`, `edit_version.*`.

```
# bankstander settings: one key=value per line; a line this build doesn't read is kept.
keep_backups=last 20
removed_account=u0-5555555555555555555
removed_account=u10-12222222222222222222
edit_version.entryswaps=2
phone.font=noto_sans
phone.ui_scale=150
phone.bank_drag_hold=250
phone.last_account=u0-5555555555555555555
pc.ui_scale=125
pc.last_account=pc-…
```

- Shared by the phone and the PC (the sync folder is shared): `keep_backups`,
  `removed_account`, `edit_version.<format>`.
- Per device kind (`phone.` on Android, `pc.` elsewhere): the Display keys (today's
  `display.txt` names) and `last_account`. Ruling: a shared folder must not give the PC
  the phone's interface size or open a phone account at the PC's start.

## Modules

- `osrs_sync::settings` (new): `Doc` (the tolerant parser/renderer, the only one),
  `read` (strict: settings.txt, or while it is missing what the old sync-folder files
  say), `update` (read-modify-write under a process-wide lock, atomic `Fs::write`, then
  removes the old sync-folder files), `old_files_left`.
- `osrs_sync::removed` / `retention`: views of their keys through `settings::read` /
  `update`; their public API stays (strict reads, `NotFound` only when missing).
- `bankstander/src/settings.rs`: the Display view of a `Doc` (one key parser), the
  versions view (`versions.rs`), the last account, the local old files, and `Prefs`: the
  in-memory doc, this run's edits and the background `Writer`.

## Read flow

- Start (both): the app-private old files (`settings/display.txt`, `versions.txt`, their
  older copies in `cache/fonts/`, Android `no_backup/last_account.txt`, the desktop's
  eframe `last_account`, the desktop's no-folder `settings/settings.txt`) are read on the
  UI thread (small, local, as today) and give the first frame its values.
- Desktop with a sync folder: `settings.txt` is read at start through `LocalFs` (local
  disk, as `display.txt` was); it wins over the old files key by key.
- Android: nothing under root on the UI thread. Every account read (`Job::Status`)
  already reads `settings.txt` for the removed accounts and "Keep backups"; it now
  returns the whole `Doc`, which the app applies (Display, versions, last account) with
  this run's own edits on top. Until then: the old files' values or the defaults. The
  first-start build offer waits for that read.
- Desktop with no sync folder (ruling): the store is `settings/settings.txt` in the
  app's data folder, same format, same writer (`LocalFs`). Choosing a folder merges it
  into the folder's file (keys the file lacks) and deletes it.

## Migration order (once per old file)

1. Sync-folder files (`removed-accounts.txt`, `backup-retention.txt`): while
   `settings.txt` is missing, reads use them. The first write (`settings::update`) writes
   `settings.txt` with their values, then deletes them. If `settings.txt` exists, it
   wins and they are only deleted.
2. App-private files: on the first account read of a sync folder, their values fill the
   keys the file lacks, written by the writer; only after that write succeeded are they
   deleted (and the eframe key emptied). `cache/fonts/display.txt` and `versions.txt`
   leftovers go with them.
3. Nothing is written while nothing is there to keep (no file is created for defaults).

## Write path

- The app and controller hand `Edit`s (set a key's values, or fill a key the file
  lacks) to the `Writer` thread with the current target (the sync folder or the local
  store) and the `FsMaker`. It waits 1 s after the last edit (a typed number doesn't
  hammer the shared folder), then `settings::update`: a strict read (a failed read writes
  nothing: never defaults over an unread file), the edits, one atomic write. `flush`
  (exit, Android pause, tests) writes at once. A failed write keeps the edits for the next
  try and says so once ("Kept until the app closes: settings.txt could not be saved").
- `removed`/`retention` writes run in their jobs through the same `settings::update`.
  `Fs::forget` (a no-op but in `CachedFs`) makes the read before a write fresh.

## Cleanups

- Android log: `no_backup/log.txt` (beside the drafts), so Clear cache keeps it.
- Menus: `cache/menus/` (index and `menus-checked.txt`), moved once from `cache/fonts/`.
- `menus-checked.txt` and every settings write use the atomic write.

## Tests (RED first)

Migration from each old file; unknown keys kept; a bad value resets only itself;
no overwrite before a read; desktop with no sync folder; log location; menus move;
atomic writes. Then README storage section and a device-checklist item.
