# Whole-codebase review, round 3 (2026-12-17, main 6a83145)

Seven read-only reviewers, one per area, against the full concern list (does it work, is it safe,
is it efficient, can humans live with it, structure, verify and run, serves the user, process).
Each read rounds 1–2 and their rulings first and did not re-report fixed or accepted items.
Area reports: `.superpowers/reviews/2026-12-17-r3/*.md` (git-ignored working notes).

**Totals: 0 Critical, 3 Important, 39 Minor** (after merging duplicates found by two areas).

Areas: sync core (0/0/8), Android root and security (0/0/3), formats, downloads and supply chain
(0/0/5), editor logic (0/1/8), UI, UX and accessibility (0/1/8), performance and resources
(0/0/5), structure, tests and DX (0/1/8). The structure review lost its shell two-thirds through;
its unchecked part (CopyEdits coverage) was covered by the sync-core review.

## Important

| id | finding | recommendation |
|---|---|---|
| I1 (R3-UI-1 + SC-1, SC-2) | "Back up now" always makes a set, then retention prunes the last N **per file kind**, blind to content: N taps push N older, different states out, and differing per-kind counts (copy-edit backups, a file appearing) split snapshot sets. Deletions only show in Results. | Retention counts **snapshot sets** (by timestamp+round), never splits a set; Back up now makes no set when the newest set holds the same bytes ("Already backed up (same as HH:MM)"); the note/toast says how many old backups were deleted; KEEP_NOTE names Back up now. |
| I2 (EC-1) | On the phone the start-up draft check runs before settings.txt is read, so "Continue" version answers are unknown: a draft of a file in an accepted unknown version is treated as read only, not restored, and the next draft write deletes those edits. | Run the draft check after the first settings read (or re-evaluate read-only once answers arrive); never delete a draft whose files were skipped as read only. |
| I3 (F1) | This repo's root is also the PC sync folder; `<sync>/settings.txt` now holds real account ids and is not in `.gitignore` (only the retired files are). The next `git add -A` commits them. | Add `/settings.txt` to `.gitignore` (and check `git ls-files` stays clean of ids). |

## Minor, by theme (recommendation in brackets)

**Data integrity and durability**
- A1 + SC-6: neither the root write nor `LocalFs::write` makes the rename durable (no folder sync after `mv`/rename); a power loss can drop a just-written backup or game file on f2fs/ext4. [fix: sync the folder after the rename on both paths]
- SC-7: snapshot rollback keeps a destination whose write failed after it landed (e.g. root timeout after `mv`). [fix: roll back every destination of the set that didn't exist before]
- SC-3: a damaged `synced.txt` is kept forever and adds a red line to every Save/Copy/Restore. [fix: move it aside as `synced.txt.damaged` once and start a fresh record]
- SC-4: Save into a folder opened on a PC client account backs up per file, not a snapshot, and leaves `current/pc-*` stale. [fix: treat a PC client account folder as that account (snapshot + copy update)]
- EC-3: the conflict-answer job reads and merges without checking the game is closed. [fix: check_closed before the read]
- EC-7: the "don't restore a draft over other unsaved edits" guard is only in the view. [fix: enforce in `draft_answered`]

**UX and accessibility**
- R3-UI-6 + EC-2: Restore's unsaved-edits question and "Discard and restore" ignore the ticks (same as the Copy fix in round 2). [fix]
- R3-UI-4: 360/384 dp phones get only 100 % Interface size (the 320 pt fit rule), undoing round 2's U2. [fix: 125 % from 288 pt if Compact layouts hold, else 110 % step; explain a lone step]
- R3-UI-5: the fit rule ignores height; 200 % in phone landscape leaves ~190 pt. [fix: minimum scaled height too]
- R3-UI-2: the card's "Last saved … · backed up" moves on Back up now. [fix: "Last backup HH:MM" or track the last game write]
- R3-UI-3: list-only dialogs (Backups, Licences) close with "Cancel". [fix: "Close"]
- R3-UI-7: Back up now from the list loses "Force close" when the game runs. [fix]
- R3-UI-8: Android text fields allow autocorrect and keyboard learning (search, tag names). [fix: NO_SUGGESTIONS + no personalised learning]
- R3-UI-9: backup sizes in raw bytes; empty list shows the tap hint. [fix]
- EC-5: a failed settings write asks for no frame, so its toast waits for the next input. [fix: give the writer a Repaint]

**Phone resources and robustness**
- A3: every settings write on the phone starts its own `su` shell (each Display change, each live open). [fix: share the job shell or one settings shell; coalesce]
- A2: the first shell's 15 s READY timeout includes the root manager's grant prompt, so a slow first tap switches to per-call `su` for the whole run. [fix: don't count prompt time / retry once with the persistent shell]
- EC-6: the Android restart path doesn't wait for the settings writer before `exit(0)`. [fix: wait briefly (bounded)]
- P3-1: the Licences dialog lays out all 1,203 paragraphs every frame (100–400 ms on a phone, unmeasured). [fix: virtualised rows]
- P3-2: pruning many backups deletes one file per root command and logs a line per file. [fix: batch deletes, one log line per account+kind]
- P3-3: every refresh stats each account's whole backup folder. [fix: names only]
- P3-5: the daily menus check downloads the full 1.5 MB caches.json. [fix: conditional GET]
- FNS-2: one 64 MiB body cap for every download though a group is ≤ 16 MiB and caches.json ~1.5 MB. [fix: per-request caps]
- EC-8: Save clones the whole workspace incl. undo/redo on the UI thread. [fix: snapshot as the disk check does]

**Verification, observability, docs, DX**
- F3: root-script `sh_` tests never run in `--strict` (only when rootfs/rootshell are staged), yet aren't reported skipped. [fix: always run in --strict]
- P3-4: perf budgets miss restore, Back up now and many-backups snapshots; tiny fixture. [fix]
- FNS-1: no fuzz/mutation tests for the parsers although round 2 said "fuzzed". [fix: a proptest/bolero-style no-panic test per parser]
- EC-4: a refused run logs "Save: refused" without the reason. [fix]
- F2 + EC-9: docs/todo.md lists the fixed `unsaved_target` item and points at the finished plan. [fix]
- SC-5, SC-8: sync-folder.md hand-copy instructions and `synced.txt` wording out of date. [fix]
- F4: README's screenshot filter also runs `font_screenshots`, which needs `BANKSTANDER_FONTS`. [fix]
- F5: README step 2 hard-codes this PC's JRE path before the JDK is installed. [fix]
- F6: only `*.md` pinned to LF; a default Git-for-Windows clone breaks the shell scripts. [fix: `*.sh`, hooks `eol=lf`]
- F8: no earlier APK is kept; rollback means rebuilding. [fix: build-apk.sh keeps `dist/bankstander-<version>-<commit>.apk`]
- F9: cargo-apk version only a comment. [fix: pin in docs/script; note upstream status]

**Portability and supply chain (Linux/macOS)**
- F7 + FNS-5: README presents Linux and macOS as desktop targets, but the PC client is found only via LOCALAPPDATA, android-env.sh assumes Windows, and cargo deny/about cover Windows+Android only. [ask: keep Linux/macOS as targets (then add them to deny/about and make paths portable) or say "Windows and Android" for now]

**Uncertain, needs a live check**
- FNS-3: `latest_cache` may pick an incomplete newest OpenRS2 cache. [check the live JSON; prefer complete caches]
- FNS-4: wiki paging over a non-unique sort key could skip a row at a page boundary. [add a tie-break sort key]

## Strengths (all areas)
- Backups before every game write, atomic writes, strict reads, and "every doubt leans toward a backup" hold throughout; no data-loss path found in sync core.
- Root layer: no shell-injection path found; paths are quoted/validated, temp names per shell.
- Parsers reject bad bytes without panicking in every case tried; downloads are CRC-checked and capped; cargo deny passes.
- UI states (busy, error, empty) are explicit; accessible names are fuller than visible text; local time and number grouping are consistent.
- Repaints are one-shot; per-frame work is bounded to what's in view; root commands are batched and pinned by tests.
