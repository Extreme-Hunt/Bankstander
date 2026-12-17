# Todo

Active plan: [Review round 2 fixes (2026-12-17)](superpowers/plans/2026-12-17-review2-fixes.md).
The findings are in [`reviews/2026-12-16-full-review-2.md`](reviews/2026-12-16-full-review-2.md);
earlier rulings are in `superpowers/rulings/`. The per-task ledgers (briefs, reports,
reviews) are in `.superpowers/sdd/`, which git ignores.

## Review round 2 fixes (2026-12-17)

- [x] T1 osrs-sync write path: the version rule checked at the write
- [x] T2 Version gating and the save flow in the editor
- [x] T3 Settings out of the cache folder (`settings/`, Android `no_backup/settings`)
- [x] T4 Drafts and logging (Copy log, the phone's `log.txt`)
- [x] T5 Android build scripts and the check gate (`--quick`, `--strict`, `--full`)
- [x] T6 Tests and the device checklist
- [x] T7 UI and accessibility (Copy ticks, the build offer, Android 125 %)
- [x] T8 Docs, todo, specs, and structure-only refactors

## Cleanup (2026-12-17)

- [x] No migrations or old paths left: settings files before `settings.txt`, the menus'
  move out of `cache/fonts`, the old drafts folder, `draft.bin` and draft format 1, the
  old icon cache, backup names without the `Z` (no longer backups); dead code removed
- [x] Writes to the game (Save, Copy settings, Restore) back up only the game's files, never the snapshot in `current/`; a Copy's refresh of its source's snapshot backs up nothing

## Snapshots (2026-12-17)

- [x] Backups are snapshots: before Save, Copy settings or Restore writes to the game,
  every game file of the account is backed up as one set (none when the newest set holds
  the same files); "Back up now" in ⋯ and the Backups list always makes one; a restore
  puts back only the ticked files of a set
- [x] Cleanup review: a Copy's refresh backs up a copy file edited since its last sync;
  the open helpers flush the settings writer; the small findings fixed

## Open

- [ ] Copy settings from an account whose `current/` folder is open with unsaved edits
  (Open folder…): the source-side unsaved-edits question looks only at the game folder.
- [ ] Drafts in an earlier format (format 1, `draft.bin`) are logged as ignored at every
  start and never deleted.

- [ ] Device checks: run [`device-checklist.md`](device-checklist.md) on the phone
  (KernelSU Next) and the Windows desktop, and record the outcome in README › Known
  limits (it says "not yet recorded" until then).
- [ ] A private remote for the repo (review 2, User-S3): the owner's decision; until
  then the only copy is this PC.
- [ ] Before any public release: read emoji-icon-font's upstream list of glyph sources
  and add their notices if any require it (review 2, Safe-S2).
- [ ] Copy log on the phone: if the phone never answers the clipboard request, the
  button stays off until the app restarts (no timeout).
- [ ] Copy settings: the question about an open target account with unsaved edits
  (`unsaved_target`) is asked whatever files are ticked, even when its edits are only
  in files left unticked.

## Done

Earlier plans, all complete (their plans are in `superpowers/plans/`): Bankstander
(2026-12-02), review fixes 2026-12-09 (R1 to R9), 2026-12-14 (T1 to T15) and 2026-12-16
(T1 to T5), and the UX overhaul's steps 1 to 6 (2026-12-15 and 2026-12-16; step 6,
density, is done: its ledger in `superpowers/rulings/2026-12-16-ux-step6-ledger.md` ends
"Plan complete"). Later follow-ups without a plan of their own (fonts and Noto Sans,
Interface size, file versions, the hold-before-dragging settings, the root speed-ups) are
covered by review round 2. The specs describe the app as built, with the Superseded
notes.
