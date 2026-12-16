# Whole-codebase review, round 2 (main 517b94f)

Seven read-only reviewers, one per concern group, each checked against the first review (`2026-12-16-full-review.md`): findings are marked NEW, STILL OPEN or FIXED.

| Area | Critical | Important | Minor |
|---|---|---|---|
| Does it work (correctness, errors, concurrency, data integrity) | 0 | 0 | 10 |
| Is it safe (security, privacy, supply chain) | 0 | 0 | 6 |
| Is it efficient (performance, resources, scale, cost) | 0 | 0 | 10 |
| Can humans live with it (readability, maintainability, simplicity, consistency, docs) | 0 | 1 | 13 |
| Is it well structured (architecture, API, modularity) | 0 | 1 | 12 |
| Can you verify and run it (tests, observability, deployability, portability) | 0 | 3 | 9 |
| Does it serve the user + process (UX, a11y, i18n, fitness, DX, compliance) | 0 | 0 | 18 |
| **Total** | **0** | **5** | **78** |

## Important findings

1. **Settings live in the cache folder** (humans): `display.txt` (font, Interface size, hold delays, herb labels) and `versions.txt` (Continue answers) are in `<cache>/fonts/`; Android "Clear cache" resets them and the README calls that folder safe to delete.
2. **Save "Keep my edits" on an unmergeable file skips the version check** (structure S2-1): `controller/save.rs:100,107` saves without re-reading; `save_profile`/`write_to_game` never check versions. Fix: enforce the version rule at the write in osrs-sync (push/save may not change a file's version; restore may).
3. **No enforced checks** (verify V-1): no CI, hook not installed, `check.sh` reports "All checks passed" while skipping `cargo apk check`/`cargo deny` when unavailable.
4. **16 KB page size** (verify V-2): `libbankstander_android.so` is 4 KB aligned; it won't load on 16 KB-page Android 15+ devices. Fix: `-z max-page-size=16384` or NDK r28+.
5. **Phone-only paths untested on a device** (verify V-3): root shell under toybox/mksh, draft flush on pause, timeout path, Save/Copy/Restore on a phone.

## Notable Minor findings

- W-1: a deleted folder's "still there?" check is answered from the job cache, so it can't report a failure.
- W-2: Save's disk check/merge run before the game-running check (tiny window).
- W-3/W-4: a swap file without a final newline is "cut short" for the sync; empty or BOM'd files show `unknown file version ""`.
- W-5/W-6/W-7: misleading messages when listing accounts/backups fails; a draft that can't be written is only logged.
- W-8: one fixed temp name per root write; a retried save after an unkillable-shell timeout could tear a file.
- P1/P2: some caught panics log their message; an account name reaches the log.
- S1: OpenRS2 downloads aren't CRC-checked; >64 MiB bodies are cut silently (parsing still rejects them).
- Quill 8 still built but unused; README/docs/todo.md out of date; `ui/widgets.rs` 2,300 lines.
- Flake causes: `unsaved_edits_are_drafted_at_most_every_30_s` (draft thread vs test clock), `removed_scene` (`wait_idle` ages the Undo toast; use `wait_idle_still`).

The full per-area reports follow.


---

## Review round 2: "Does it work?" (correctness, robustness, concurrency, data integrity)

Scope: HEAD 517b94f. I went deep on osrs-formats (swaps, prefs, tags, merges), osrs-sync (ops, versions, cache, backup, restore, retention, synced, delete, removed, accounts, fs, the rootfs write script and the root shell's timeout handling), and the editor's session, controller (save, jobs, poll, prompts, ops, versions), drafts and versions. This was a read-only review: I built nothing and ran no tests.

Totals: **0 Critical, 0 Important, 10 Minor** (7 new, 2 still open, 1 partly fixed with a residual).

## 1. Verdicts

- **Correctness.** Very good. The three-way merges (`SwapFile::merge`, `Prefs::merge`, `tags::merge_tags`) are careful:
  - every fallible step comes before the model is replaced (`Session::merge_with_disk`);
  - a merge that would leave unreadable tags falls back to the user's tags and reports it as a clash.

  Version handling is consistent on all sides: a file must read cleanly to be accepted, versions compare as numbers, a merge or write never crosses versions, and the draft restore and push agree with each other. The two old Important findings are fixed. What is left is edge wording and one leftover leniency mismatch (a swap file with no final newline).
- **Robustness.** Strong. "Missing" is still kept apart from "couldn't check" throughout. Failed reads lock a file and never feed a write. Errors reach Results or toasts. Two gaps:
  - Some lenient listings show a misleading message on a read failure ("no longer kept", "log in with it once first").
  - A draft that can't be written is only logged.
- **Concurrency.** Sound:
  - one job slot, with the quiet check dropped when a job starts;
  - revision checks on every result that would replace the session;
  - the draft keeper always takes its locks in the same order (write, then state);
  - `drafts.saved` runs on the job thread before the read-back, so the floor logic holds;
  - a restore over other unsaved edits is refused (DRAFT_BUSY).

  The new per-job `CachedFs` is correct for reads and writes. It forgets everything at every game check and stop. One side effect: it answers the delete's "is it gone?" check from memory. The only theoretical race involves an unkillable root shell after a timeout.
- **Data integrity.** Strong:
  - backup before every write, never overwriting an existing backup, with reuse when the bytes are identical;
  - temp file, flush, then rename, on the desktop and over `su`;
  - "Keep my edits" now merges instead of replacing the whole file;
  - partial saves record what they wrote (`note_written`);
  - drafts carry their opened-from bytes and merge on restore;
  - retention protects the backups the current operation made, reused (`BackupThere`) or restores from.

  Copy, restore and save are idempotent: the second run reports "Unchanged" and the backup dedupe makes no new copy.

## 2. Old findings (Review 1 of 2026-12-16-full-review.md)

| Old | Status | Evidence |
|---|---|---|
| [Important] "Keep my edits" replaces the whole file | **FIXED** | `Prefs::merge` (prefs.rs:289), `SwapFile::merge` (swaps.rs:244), `merge_tags` (tags.rs:81). `Session::merge_with_disk` (session.rs:581). `Conflict::merge` (controller/mod.rs:186). The merged save runs from `check_disk_for` and `resolve_conflict` (controller/save.rs:32-127). The dialog now says "yours of these are saved, with the game's other changes" (prompts.rs:302). |
| [Important] Sync calls CRLF/BOM swap files damaged | **Partly fixed** | CRLF is fixed: `looks_damaged` strips `\r` (ops.rs:202-207). A BOM is now "no version" on both sides on purpose (swaps.rs:171-173, `rejects_a_bom`). The residual (no final newline) is W-3 below. |
| [Minor] Hide-then-unhide leaves phantom unsaved edits | **FIXED** | `Session::prefs_bytes` drops an empty kind-3 section the file as read didn't have (session.rs:886-898). `Prefs::merge` only adds the section when the list differs (prefs.rs:300). |
| [Minor] Game check once per operation | **STILL OPEN** (W-9) | `push_to` still calls `ensure_closed` once (ops.rs:450), not per target. |
| [Minor] Damaged synced.txt overwritten with this run's lines | **STILL OPEN** (W-10) | `read_strict` still returns `parse(&b).unwrap_or_default()` (synced.rs:93). |
| [Minor] `rows_of` overflow | **FIXED** | `saturating_add(2).min(MAX_ROWS)` (bank_state.rs:160). |
| [Minor] `write_tags` deletes tag records the order list doesn't point to | **FIXED** | Only listed slots that are not passed in are removed. A new tag takes an unlisted slot only when no other slot is free (tags.rs:234-261). |
| [Minor] App caches renamed without fsync | **FIXED** | items: `osrs_sync::write_atomic` (app.rs:145). menus: `write_atomic` (menus.rs:116). fonts: `write_atomic` per face (fonts.rs:82). The leaf crates no longer write themselves; their remaining `std::fs::write` calls are in tests. |

## 3. Findings (most severe first)

**W-1 [Minor] NEW. The delete's "is it gone?" check is answered from the job's memory, so it can never fail.** `crates/osrs-sync/src/delete.rs:205-216` and `crates/osrs-sync/src/cache.rs:89-93, 117-119, 327-335`
- What: `delete_account` runs `fs.remove_dir_all(dir)`, then `fs.is_dir(dir)` to catch "it is still there". In the app every job's `Fs` is a `CachedFs` (controller/jobs.rs:66-81). Its `remove_dir_all` records `is_dir[p] = false` on success (`Memo::removed`), and `is_dir` answers from `known_dir` without asking root. The check is dead code in production; only the tests' bare `MemFs` exercise it.
- Scenario: on the phone, `rm -rf` exits 0, but something recreates the folder at once (a FUSE or sync quirk, or the game folder being recreated). Results says "Deleted", and the removed line is taken out, although the folder is there.
- Fix: in `CachedFs::remove_dir_all`, forget `p` (`m.forget(p)`) instead of recording it as missing, or give `Fs` an uncached `exists_now`. Add a test that runs `delete_account` through `CachedFs` over a `MemFs` that keeps the folder.

**W-2 [Minor] NEW. A save's disk check and merge run before the game check that decides the write.** `crates/bankstander/src/controller/save.rs:49-79` (`changed_on_disk` and `Conflict::merge` run first), then `ops.rs:816` (`ensure_closed` inside `write_to_game`)
- What: in the Save job, the comparison with disk and the merge happen first. The game check comes later, inside `save_profile`. `CachedFs` empties its memory at that check, so the backup reads the newest file. The merged model, however, was built from the older read.
- Scenario: on the PC, the user presses Save just as they quit the client. The client writes preferences2.dat on exit in the milliseconds between the disk check and `tasklist`. The check then says "closed", the save backs up the game's new file and writes the merge made against the older file. The game's last changes survive only in the backup. The window is very narrow.
- Fix: in `check_disk_for` for `Check::Save` on a game target (or a PC account folder), call `osrs_sync::check_closed(fs)` first. If the game runs, return the refusal without merging. Otherwise read and merge after it.

**W-3 [Minor] STILL OPEN (residual of old Important #2). A swap file without a final newline reads fine in the editor but is "cut short" to the sync.** `crates/osrs-sync/src/ops.rs:209-210` vs `crates/osrs-formats/src/swaps.rs:170-181`. The effect on the open session is at `crates/bankstander/src/session.rs:503`.
- Scenario: on the desktop, the user edits entryswaps.dat in Notepad and saves it without a trailing newline.
  - Every pull or copy from that account fails with "damaged (it is cut short…)", and a restore of a backup holding it is refused.
  - In the open session the unedited file is taken as mid-write, so the quiet check never reloads it: the editor keeps showing the old content until something edits that file.
- Unverified: whether the PC client itself ever writes a file without a final newline. There is still no PC swap fixture.
- Fix: decide which leniency is real.
  - If a final newline is only a heuristic for "mid-write", keep it for the game file while the game runs (as `pull_one` already does via `running`), and accept it in copies and backups.
  - Otherwise, have `SwapFile::read` reject the missing newline too, so both sides agree.

**W-4 [Minor] NEW. An empty (0-byte) swap file is locked as `unknown file version ""`.** `crates/osrs-formats/src/swaps.rs:145-155, 170-175`; `crates/bankstander/src/session.rs:297-305`
- What: `read(b"")` gives header `""`. `parse_any_version` returns `UnknownVersion { found: "" }`, so the session shows `Locked("unknown file version \"\"")`. The sync calls the same file "empty" (ops.rs:192). The same path shows a BOM'd file as `unknown file version "ï»¿1"` (mojibake), while the sync says "its first line is not a version number".
- Scenario: a phone account whose entryswapsalt.dat exists but is empty. The Shift-click screen says the file is in an unknown version, which points the user at the wrong cause. It can't be edited, and a copy from that account stops at that file.
- Unverified: whether the client ever leaves a 0-byte swap file.
- Fix: in `Session::load`, map an empty or non-numeric header to the same reason `looks_damaged` gives ("it is empty", "its first line is not a version number"). Consider treating an empty swap file as an empty version-1 file, `SwapFile { header: "1", lines: [] }`, read-only until edited.

**W-5 [Minor] NEW. A failed account listing reads as "Account … is not in the game on this device; log in with it once first".** `crates/osrs-sync/src/ops.rs:416-418` (`pull_account`); `crates/osrs-sync/src/restore.rs:49-51` (`restore_to_game`); also reached through `sync_op`'s pull (controller/jobs.rs:396)
- What: both check `discover(fs, l).accounts.contains(a)` and ignore `discovered.failed`. `push_to` handles that case correctly (ops.rs:460-466).
- Scenario: a `su` hiccup during the users listing, or a `stat_many` failure for that account's files. A copy or a restore then says the account must be logged in first. The user goes and logs in, which wasn't the problem. Nothing is written, so no data is at risk.
- Fix: as in `push_to`, check `discovered.failed` for `a.place` first and report "Could not read the accounts on …; nothing was copied/restored".

**W-6 [Minor] NEW. A backup listing that fails looks like "no backups" or "That backup is no longer kept".** `crates/osrs-sync/src/backup.rs:245` (`list_backups` is lenient), used by `controller/ops.rs:216` (Backups…) and `:227` (a save toast's Restore), and `controller/poll.rs:384-388`
- Scenario: after a save, the user taps Restore on its toast. The listing over `su` fails once, and the toast says "That backup is no longer kept". The user believes retention deleted their restore point, although it is on disk. Backups… shows an empty list in the same way.
- Fix: use a strict listing for those two user-facing paths (`retention`'s `entries_strict` pattern already exists). A read failure becomes a failed run, "Could not read the backups: …". Keep the lenient one for the account status and for pruning.

**W-7 [Minor] NEW. A draft that can't be written is only logged.** `crates/bankstander/src/drafts.rs:624-628` (write error), `:584-589` (unencodable text), `:604-611` (`to_bytes` error)
- What: when `write_atomic` fails (full storage, a permission problem) it is retried every 30 s and logged, but never shown. When the text can't be encoded, the older draft is left as it is, silently.
- Scenario: on a phone with full internal storage, the user edits for an hour. Every draft write fails, and the user, who can't see logcat, believes a crash is covered. Then the process is killed and the edits are gone.
- Fix: after the first failed periodic write for a revision, push one Failed toast ("Unsaved edits can't be kept as a draft: …"), and clear it on the next success. The save refusal for unencodable text already says why, so that case can stay silent.

**W-8 [Minor] NEW, theoretical. Root writes share one fixed temporary name per file.** `crates/osrs-sync/src/rootfs.rs:231-233, 264` (`t=<dst>.osrs-tmp`), with the timeout latch at `rootfs.rs:660-686` and unkillable shells (KernelSU; see rootshell.rs:615)
- What: every write to `dst` uses `<dst>.osrs-tmp`, and starts by `rm -f`-ing whatever is there.
- Scenario, which needs a 30 s stall:
  1. A write times out while its shell sits in the fallback global `sync`, and that `su` can't be killed.
  2. The user taps Check again and saves again. The new write removes and recreates `$t` and starts `cat`.
  3. The old script wakes and runs `mv -f "$t" "$d"`, moving the new, half-written temp file over the game file. The new script's `chown` then fails ("f"), and it reports a failed write.
  4. The game file is now torn. The backup made just before still holds the old bytes.
- Fix: name the temp file per write (`<dst>.osrs-tmp.<pid>-<n>`). Have the stale-temp clean-up in retention match the prefix rather than the exact suffix.

**W-9 [Minor] STILL OPEN (old "game check once per operation").** `crates/osrs-sync/src/ops.rs:450` (`push_to`). The same applies to `sync_op` (controller/jobs.rs:393, then the pull, then `push_to`'s check).
- Scenario: a copy to several phone accounts over `su` takes seconds. The user starts the game meanwhile, and it writes over files that were just pushed.
- Fix (unchanged): call `ensure_closed` again before each target. `CachedFs` already forgets everything at each check, so the per-target reads stay fresh.

**W-10 [Minor] STILL OPEN (old "damaged synced.txt overwritten").** `crates/osrs-sync/src/synced.rs:91-95`
- What: `read_strict` turns a record that reads but doesn't parse into an empty one. `record_synced` (ops.rs:259-268) then writes only this run's lines, although its comment says an unreadable record is kept.
- Fix (unchanged): return `InvalidData` for a record that doesn't parse, so `record_synced` leaves it alone and says so.

## 4. Checked and fine (no finding)

- `CachedFs` (cache.rs) keeps its memory in step on every write, remove and mkdir, never caches errors, and empties its memory at `game_running`, `stop_game` and `recheck_root`. Write paths (save, push, restore) always run the game check before their "unchanged" and backup reads.
- `Keeper` lock order is write, then state, in `flush`, `forget`, `adopt`, `refresh`, `remove`, `drop_files` and `drop_replaced`. `offer` takes the state lock only. Nothing deadlocks, and no stale draft outlives a save: `drafts.saved` runs on the job thread before the read-back revision exists.
- A draft restore can't replace other unsaved edits (DRAFT_BUSY), and a legacy draft can't be restored over a newer named one (DRAFT_OLDER).
- `adopt_saved` doesn't bump the revision. That is safe: no job can hold a pre-save clone with that revision, because the quiet check is dropped at job start and there is one job slot, and `drafts.refresh()` re-snapshots.
- Format reading:
  - the Windows-1252 round trip is exact for all 256 bytes;
  - prefs parsing is bounds-checked, strict on key order and trailing bytes, and the version byte is read first;
  - an unknown version is used only when the bytes round-trip exactly;
  - `same_version("01", "1")` is consistent everywhere (is_known, Versions, merge, the header written back).
- Merge edge cases:
  - a menu removed by the user and changed by the game is a clash, and the user's removal wins;
  - a tag added by both sides in the same slot moves the game's tag to a free slot;
  - with no free slot it is a clash, and the game's tag survives only in the backup, which is reported.
- Restore, push and save read and check every source before writing. Backup naming never collides (`BackupTo::free`). Retention never deletes a backup that is protected, unparsed, in the wrong folder, or in a group where a clock set back made the fresh backup look old.
- Windows: `LocalFs::write` renames over the destination (MoveFileEx replaces it), and a failure leaves the old file and removes the temporary one. PC-folder detection goes through `canonicalize`, so case and short names don't hide it.

## 5. Not checked / couldn't verify

- Whether the PC client writes swap files with CRLF, or without a final newline, and whether a 0-byte swap file occurs on the phone (W-3, W-4). There are still no PC swap fixtures.
- On-device root behaviour: which flush is picked, `restorecon`/`chcon` results, and KernelSU's unkillable `su` with a script really stuck in `sync` (W-8 is from reading the scripts only).
- I didn't run any tests, or build anything (per the brief). W-1 was confirmed by reading `CachedFs` and the `FsMaker::make` path, not by a test.
- The UI layer, Java, osrs-items, menus, fonts and js5 internals are outside this area.

---

## Review round 2: "safe" (security, privacy, supply chain)

HEAD 517b94f. Baseline: docs/reviews/2026-12-16-full-review.md, Review 2 (Is it safe?), at c8b5687.
I read the 81 commits since then, focusing on what is new in this area: `rootfs.rs` (`stat_many`, the per-file flush probe, the owner and label rules for writes), `rootshell.rs` (the frame header), the new `cache.rs` (`CachedFs`), `versions.rs` (unknown file versions), `restore.rs` and `accounts.rs`, the controller split (what gets logged), the panic hook, `file_log.rs`, the bundled fonts and their notices, `deny.toml`, the Cargo files and the lock, `.gitignore`, and `scripts/*.sh`.

Read-only: no cargo runs. I checked the advisory DB that `cargo deny` uses (`~/.cargo/advisory-dbs`, last fetched 2026-12-16 11:38) by hand against `Cargo.lock`.

## Verdict

- **Security: still good.** Every new root script (`stat_many_script`, the flush probe, the one-`stat` frame header) builds its commands from fixed text plus `sh_quote`d paths. The batch stat also refuses paths that contain control characters, so a newline can't forge another path's answer. Each path still gets its own symlink check inside the same command. I found no injection, traversal or new race beyond the symlink race already accepted.
- **Privacy: still good, with two small leaks into the logs** (P1, P2 below).
- **Supply chain: still good.** The new Noto Sans, Noto Emoji and emoji-icon-font are covered in the notices with their real copyright lines (checked against each TTF's `name` table). Every advisory in the current DB that names a locked crate is patched in the locked version.

Counts: Critical 0, Important 0, Minor 6 (4 NEW, 2 STILL OPEN worth repeating). The accepted or ruled findings that are still open are listed at the end.

## Findings

### P1 [Minor, NEW] Job panics still log the panic message in release builds
- **Where:**
  - `crates/bankstander/src/controller/jobs.rs:487`: `on_panic` → `failed_run` → `Report::fail`, which runs `log::warn!("{text}")` (`crates/osrs-sync/src/report.rs:199-200`).
  - `crates/bankstander/src/android.rs:53`: `flush_draft`'s `catch_unwind` logs `panic_message`.
  - `crates/bankstander/src/app.rs:318` (menus load) and `app.rs:360/376` (font rebuild).
- **What:** the panic hook was fixed. In release it now logs only the location (`lib.rs:44-73`), because "the panic message may hold text the user typed". But every `catch_unwind` site sends the caught message to `log::warn!`/`log::error!` anyway. The jobs (Save, Copy, Restore…) and the draft flush are exactly the code that holds typed tag names and swap text.
- **Scenario:** the panic doesn't need to be explicit. A slicing bug on a tag name or swap option (for example, `&name[..n]` inside a multi-byte Windows-1252-decoded char) panics with Rust's standard message, `byte index n is not a char boundary; it is inside 'é' … of `<the string>``. The Save job catches it, and the user's typed text lands in logcat or `log.txt`, breaking the rule in `file_log.rs:4`. I found no such panic site today, so this is hardening.
- **Fix:** in release, log only "stopped with an error (panic)" at these sites. For example, `spawn_job` could use `report.fail_private(format!("Stopped with an error: {m}"), "Stopped with an error")`, and `android.rs:53` could drop the message unless `cfg!(debug_assertions)`. Results can still show the message.

### P2 [Minor, NEW] Account display names now reach the log
- **Where:** `crates/bankstander/src/controller/poll.rs:517-518` builds `"{name}: its files could not be read again, so what is open is kept ({why})"` with `name = self.describe(..)`, which is `AccountsList::label`, "Test Main · Personal" (`controller/accounts.rs:104`). That note is logged twice: at `poll.rs:484` (`log::warn!("{note}")`) and through `poll.rs:325-327` (`report.fail(note)` → `log::warn!`).
- **What:** the baseline found that "account display names are not logged". The controller split added this path, and the label holds the in-game name read from prefs key 0x0234.
- **Scenario:** the account is open. A disk check or reopen reads nothing back (root refused, the game folder is briefly unreadable). Logcat or `log.txt` then holds the RuneScape name next to the `u0-<id>` key, and a shared bugreport exposes it.
- **Fix:** log a key-only version of the note, using `fail_private(text, &logged)` with `logged` built from `a.key()` or "the open account". Keep the label in Results only. A test in the style of `native_bus.rs:261`, asserting that no logged line contains "Test Main", would pin this.

### S1 [Minor, NEW] OpenRS2 downloads are trusted on TLS alone, and the body cap truncates silently
- **Where:** `crates/osrs-js5/src/openrs2.rs:43-50` (`take(MAX_BODY)` with no check for "more"), and `crates/osrs-js5/src/reftable.rs:66` (`r.skip(count * 4)?; // CRCs`).
- **What:**
  - The reference table carries a CRC for every group, but `group()` never compares the downloaded group with it. The only integrity guarantee is TLS to archive.openrs2.org.
  - A body over 64 MiB is cut at 64 MiB with no error. Today the later container-length check or JSON parse rejects it, so this is safe, just undiagnosed.
- **Scenario:** a stale or corrupted mirror object, or a CDN error page served with 200. The parsers are fuzzed and the fonts are checked by skrifa before use, so the worst outcome is wrong menu options or glyphs rather than memory safety. This is low risk.
- **Fix:** optional. Check `crc32(container bytes)` against the reftable entry before decoding. Read `MAX_BODY + 1` and fail with "larger than …", as `icon_body` already does (`osrs-items/src/lib.rs:299-303`).

### S2 [Minor, NEW, unverified] emoji-icon-font glyph provenance
- **Where:** `crates/bankstander/assets/fonts/emoji-icon-font.ttf` and `emoji-icon-font-LICENSE.txt` (MIT, John Slegers). `THIRD-PARTY-NOTICES.txt:221-237`.
- **What:** the file's `name` table has no copyright or licence records, only "emoji" and "Version 1.1". The MIT notice follows egui's `epaint_default_fonts`, which ships it the same way, so this is consistent with upstream practice. The upstream project describes itself as merging glyphs from other icon fonts. I could not confirm offline whether any of those carry their own attribution terms (for example, OFL notices for Font Awesome or Elusive glyphs).
- **Fix:** none needed for personal use. Before any public release, read the upstream README's list of sources and add their notices if required.

### STILL OPEN worth repeating

- **[Minor, STILL OPEN, old Review 2 "Account ids and paths go to logcat"]** — `crates/osrs-sync/src/report.rs:198-233`, `retention.rs:209,311,331`. Unchanged: full `u0-<id>` keys and paths are still logged. The new paths above add display names on top (P2).
- **[Minor, STILL OPEN, old Review 2 "sync folder is a trust boundary"]** — the optional README/sync-folder.md note was not added (grep finds no "storage access"/"account name" warning). The new `versions.rs` check adds one more format gate on pushed or restored data (`restore.rs`: an unknown version must be accepted and read cleanly), which narrows what a tampered copy can carry. Otherwise the design is unchanged and accepted.

## Old findings in this area now FIXED

- **.gitignore signing guard:** FIXED. `.gitignore:15-18` adds `*.keystore`, `*.jks` and `*.password`, and `git ls-files` shows no such file.
- **Panic hook logs the whole message:** FIXED at the hook. `lib.rs:44-73` logs the location only when `!debug_assertions`, with tests at `lib.rs:277-279`. P1 covers the remaining bypass.
- **Review 7 #6, no Wiki/RuneLite attribution:** FIXED. `ui/settings.rs:183` adds `ITEM_DATA_LINE`: "Item data: OSRS Wiki (CC BY-NC-SA 3.0). Item icons and herb labels: RuneLite."
- **Review 7 #4, no CI or local gate:** FIXED (per the ledger's ruling 4). `scripts/check.sh` runs clippy -D warnings, the tests, `cargo deny check` and `cargo apk check`. `scripts/install-hooks.sh` installs it as an opt-in pre-commit hook and won't overwrite a foreign hook. Both are safe: fixed commands, `set -euo pipefail`, and the paths are quoted.

## Still open by ruling (not repeated as findings)

- **ureq 2.x** (`osrs-items`, `osrs-js5`): ruled "not changed". ureq 2.12.1 and rustls 0.23.47 are at or above the RUSTSEC-2026-0285/0346-0349 patch levels. rustls-webpki is 0.103.17 (patched for 0382). webpki-roots 1.0.12 is patched for 0381 (≥1.0.10), and the 0.26.11 shim is listed as unaffected.
- **jni 0.21.1 + 0.22.4 duplicate:** ruled "bump when next touching android.rs". It is still in the lock, and `android.rs` changed by only 2 lines.
- **Symlink/FIFO race inside one root script:** accepted. The new `stat_many` has the same check-then-act window (`__osrs_c` then `stat`), and it is a read only.
- **chrono unmaintained** (`deny.toml:10`, RUSTSEC-2026-0543): ignored on purpose, with a written reason.

## Verified as sound (new code)

- **`stat_many`** (`rootfs.rs:148-214, 1020-1042`):
  - Each path is `sh_quote`d, with its own symlink check using builtins only.
  - Only `M` (missing) comes from stat's "No such file or directory". Anything unanswered is an error, never "missing".
  - Non-absolute, non-UTF-8 and control-character paths fail alone and are never sent.
  - `accounts.rs` and `discover` filter names through `is_account_id`/`AccountId::from_key` before building paths.
- **Flush probe** (`rootfs.rs:246-330`):
  - The file argument is the literal `"$t"`, never an interpolated path.
  - The busybox paths are fixed and root-owned (`/data/adb/...`).
  - `dd if=$t of=$t conv=notrunc` rewrites the same bytes in place.
  - The probe rejects a command that "succeeds" on a path that can't exist (`$t/x`).
  - `parse_flush` only accepts an index below `FLUSHES`.
- **Write owner and label** (`rootfs.rs:236-241`): the owner always comes from the folder, never from an existing target. This fixes the old path where a target with the wrong owner kept it. The label comes from `restorecon` (as the old `perms_script` did after every write), falling back to the folder's. The temp file is still created 600 under umask 077 with `set -C`. `fix_app_perms` is no longer called in production, which is consistent with that.
- **Frame header** (`rootshell.rs:768-777`): the unquoted `$(stat -c %s -- "$__osrs_d/o" "$__osrs_d/e")` only expands to numbers. A short answer makes a bad frame (`Frame::Bad`), not mis-framed output.
- **`CachedFs`** (`cache.rs`): it lives for one job, `game_running` clears it, and every write still goes through the inner `Fs` with its symlink guard. It adds no security exposure.
- **Unknown versions** (`versions.rs`, `osrs-sync/src/versions.rs`): a file with an unknown version is written or used only if the user accepted that version and it round-trips byte for byte. In the sync paths `looks_damaged` first limits the swap header to ASCII digits, so the version text in Results and logs can't carry free text. `versions.txt` is app-private and written with `write_atomic`.
- **Fonts:** the copyright lines and versions in the notices (Noto Sans 2.015 "Copyright 2022 The Noto Project Authors", Noto Emoji 1.05 "Copyright 2013 Google Inc.") match the TTFs' `name` tables. Neither font declares a Reserved Font Name, and both ship unmodified. `notices.rs` embeds the notices and tests for the OFL and RuneLite texts. The RuneScape fonts are still built at run time, written atomically (`fonts.rs:72-94`), and parsed with skrifa before use.
- **Repo hygiene:** none of the new docs or mockups contain real ids or names. Every long numeric id in the tree is synthetic (1234567890123456789, 1444…, 1333…, 5555…, 1222…), and the fixtures are unchanged since the scrubbed baseline.

## Not checked

- I did not run `cargo deny` or `cargo about` (read-only brief). I relied on the reported green `check.sh` run and checked the advisory DB by hand. I did not regenerate THIRD-PARTY-NOTICES to confirm it is byte-identical.
- I did not run the ignored `sh_` tests, and did no on-device check of `restorecon` labelling or the flush probe under KernelSU, Magisk or APatch.
- I did not inspect the generated APK manifest (`allowBackup`). As in the baseline, drafts and `last_account.txt` sit in `no_backup`.

---

## Review round 2 — "efficient" (performance, resource use, scalability, cost)

HEAD 517b94f. Baseline: docs/reviews/2026-12-16-full-review.md, "Review 3: Is it efficient?" (5a81ed8).
Read-only; no builds or tests run. The APK sizes and ELF sections were measured on the existing
`target/release/apk/bankstander.apk` (Dec 16 22:38) and
`target/aarch64-linux-android/release/libbankstander_android.so`.

## Summary

Counts: Critical 0, Important 0, Minor 10 (6 NEW, 4 STILL OPEN).

Overall the app is still efficient. The changes since 5a81ed8 mostly improved it. Root commands
are now batched (`stat_many`, one command for every path). A per-job `CachedFs` answers repeated
checks, listings and reads from memory. A job that changes files reads the new account status
with its own root shell (`with_status`), and the draft snapshot leaves out the undo stack.
Nothing repaints continuously while idle. The Interface size and font work adds no per-frame font
rebuild: `set_fonts` runs only when the font choice changes or new fonts are installed, and
`size_text` runs only when the native ppp changes (app.rs:771-776). egui 0.35 recreates the
font atlas only when it is more than 80 % full or the text options change (epaint
fonts.rs:734-747), so the 200 % zoom only adds glyphs at the new scale.

The remaining items are small. The two cheapest worthwhile wins are both about APK size: strip
the symbol table, and subset the bundled fonts. Together they save about 1.2–1.3 MB of the
7.6 MB APK.

## Findings

### E1 [Minor] NEW — The release .so keeps its symbol table: about 0.7 MB of the APK
- Where: Cargo.toml:12-15 (`[profile.release] strip = "debuginfo"`).
- What: `strip = "debuginfo"` keeps `.symtab` and `.strtab`. Measured in the built
  `libbankstander_android.so`, which is 19.0 MB:
  - `.symtab` is 1,712,640 B (404 KB after zlib-6)
  - `.strtab` is 2,374,311 B (304 KB after zlib-6)

  That is about 4.1 MB uncompressed, and about 0.7 MB (~9 %) of the 7.64 MB APK. The .so
  itself is stored deflated (60 %). The app does not need the symbols: the panic hook logs
  only the location (lib.rs:46-60).
- Scenario: every APK download and install carries about 0.7 MB of names that nothing reads.
  Where the platform extracts native libraries, installed storage grows by about 4 MB as well.
- Fix: `strip = "symbols"` in `[profile.release]`. If symbolized tombstones are ever needed,
  keep an unstripped copy of the .so outside the APK.

### E2 [Minor] NEW — The bundled fonts are whole font files, though only about 20 symbol glyphs are used
- Where: crates/bankstander/src/ui/theme.rs:129-133. The fonts are included with
  `include_bytes!`:

  | Font | Size | Compressed (gzip) |
  |---|---|---|
  | NotoSans-Regular | 431 KB | 223 KB |
  | NotoEmoji-Regular | 419 KB | 293 KB |
  | emoji-icon-font | 324 KB | 165 KB |
  | Total | 1.17 MB | about 0.68 MB |

- What:
  - A grep of the non-ASCII characters in the editor sources finds the glyphs the UI needs
    from the symbol fonts: · … ⋯ “ ” • × ✓ ✎ ⚙ ⏷ ← → ↑ ↓ ↶ ≡ ✕ é –. Several of them are
    already in Noto Sans.
  - The game's own text is CP-1252: item, tag and option names, and the RuneScape faces
    themselves are 256-glyph CP-1252.
  - The two emoji fonts (743 KB) are therefore shipped for about 10 glyphs.
  - Noto Sans ships Greek, Cyrillic and extended Latin that game text cannot contain.
- Scenario: about 0.68 MB (~9 %) of every APK, and 1.17 MB of `.rodata` mapped in memory, is
  glyph data that is never drawn.
- Fix: commit subset fonts, made once with `pyftsubset`:
  - Noto Sans: Latin-1 / CP-1252 plus General Punctuation, Arrows and the symbols above.
  - The emoji fonts: only the used code points.

  A test can pin coverage by checking `has_glyph` for every non-ASCII char in the sources.
  The THIRD-PARTY notices stay the same (OFL allows subsetting).

### E3 [Minor] NEW — Every writing job probes how to flush again
- Where: crates/osrs-sync/src/rootfs.rs:986-1010 (`write`: `shell.flush` is `None` until the
  first write). Also rootfs.rs:961-963 (`RootFs::with` builds `Shell { flush: None }`) and
  controller/jobs.rs:73-76 (`FsMaker::make` makes a new `RootFs` per job).
- What: the answer to "which per-file fsync works" belongs to the per-job `Shell`. Each job's
  first write therefore runs the probe again: up to 5 candidates, each run twice (on the file
  and on `$t/x`), the `dd` fallback included, then `sync`. Each probe also logs
  `root writes flush with …`. The namespace pick, by contrast, is kept for the whole process in
  the static `ROOT_STATE` (rootfs.rs:700-740).
- Scenario: on a device without toybox `fsync`, every save, push or restore runs the failing
  candidates again in its first write, and each adds a logcat line. That costs some tens of ms
  per job, inside the slowest command of the job.
- Fix: keep the found `Flush` in `RootState` next to the pick, and clear it in `clear()` and
  `recheck()`.

### E4 [Minor] NEW — The hold-delay field writes display.txt, fsync included, on the UI thread at every valid keystroke
- Where:
  - crates/bankstander/src/ui/settings.rs:332-347: `hold_setting` puts the typed value in use
    as it is typed.
  - settings.rs:418-420: `out.labels = Some(s)` on any change.
  - app.rs:529-541: `apply` calls `herb_labels::save`, which is `write_atomic` with an fsync.
- What: typing "750" writes the file 3 times, each a temp write, an fsync and a rename, on the
  UI thread. The same happens for every checkbox or segment click. That part is fine: one
  write per click.
- Scenario: on the phone an fsync on f2fs can take 5–50 ms, so each digit can drop a frame
  while the number keyboard is up.
- Fix: save on focus loss or after a short idle time. Or hand the save to a background thread,
  as drafts are written (app.rs:459-462).

### E5 [Minor] NEW — Fitting a slot label lays it out several times per frame, and the shrink step makes font sizes that are never rounded
- Where: crates/bankstander/src/herb_labels.rs:337-365 (`paint_text`); theme.rs:262-269
  (`slot_label_sizes`).
- What: for every visible labelled item, every frame, the code does the following:
  1. It allocates the `Vec` of sizes.
  2. It reads the font definitions (`rs_installed`).
  3. It lays out the smallest size, then each size from the largest down until one fits, then
     the shadow: 3–5 galley lookups plus `to_owned()` copies of the text.

  When even the smallest size doesn't fit, the loop sets `size *= ratio * 0.98`, an arbitrary
  float. Every distinct `FontId` size rasterises its own glyphs into the atlas. The cell
  width follows the window width (grid.rs:151, `floor`ed but per point), so resizing a
  desktop window across many widths adds glyph sets at many sizes. The atlas is rebuilt only
  when it is more than 80 % full.
- Scenario:
  - Noto Sans with Medium labels ("Mahog", "Crystal") in narrow cells, dragging the window
    edge, keeps rasterising new sizes. The cost is small, a few KB per size, but it never ends
    until the atlas rebuild.
  - A bank screen of about 80 labelled cells does about 300 galley-cache lookups per frame.
    egui caches galleys, so this is fine, but it is wasted work.
- Fix:
  - Round the shrunk size down to a step, for example 0.5 px at the native ppp.
  - Memoise the chosen size per (text, room width, ppp, font choice) in `ctx.data`.
  - Compute `slot_label_sizes` once per ppp or font change rather than per cell.

### E6 [Minor] NEW — The swap-card height cache ignores the font, so a font switch leaves the heights of rows out of view wrong
- Where: crates/bankstander/src/ui/swaps.rs:1311-1315 (`line_key`, which hashes the name,
  options, width, ppp, sprites, open and inline) and swaps.rs:1447-1453. A row out of view
  uses its cached height.
- What: switching Settings › Font between RuneScape and Noto Sans changes how the chips wrap,
  and so the card heights. Width, ppp and `LINE_LAYOUT` stay the same, so the key does not
  change. `heights` is cleared only by `reset()` (swaps.rs:1377-1381), which does not run on a
  font change.
- Scenario: with a few hundred swap lines, after switching the font, the scroll extent is
  wrong. The scrollbar thumb and position jump as each row comes into view and is measured
  again. A "reveal selected" `scroll_to_rect` can land beside its target.
- Fix: put the resolved `game_style` / `Body` `FontId`s, or a font revision kept in
  `ctx.data`, into `line_key`. Or call `lines.reset()`/`heights.clear()` when fonts are
  installed.

### E7 [Minor] STILL OPEN (old "Account refresh cost is O(accounts x (files + backups))") — reduced, but the backup grouping is still quadratic
- Where:
  - crates/osrs-sync/src/backup.rs:242-262 (`list_backups`: `sets.iter_mut().find(...)` for
    each file)
  - controller/mod.rs:675 and controller/jobs.rs:245, where it is used only for
    `.first().at`
  - accounts.rs:172-191 (`read_names`, one root read per account)
- Fixed part:
  - discover, status_for and accounts_with_copies are one `stat_many` root command each
    (accounts.rs:44-47, 87-90; ops.rs:334-346).
  - The per-job `CachedFs` answers status_for's stats and the second listing of each backup
    folder from memory.
  - A finished job reads the new status with its own shell (jobs.rs:233-251).
- Still there:
  - Grouping is O(files × sets) per account.
  - The full grouped set list is built only to learn the newest instant.
  - The names are still N separate reads.

  Under the default Keep forever (ruled to stay), a daily user builds up about 1,000 sets and
  3,000 files per account per year. That is about 3 M comparisons per account per refresh in
  year 1 and 27 M in year 3. The refresh runs at start-up, after every Refresh, and at the end
  of every writing job.
- Fix: group with a `HashMap`/`BTreeMap` keyed by (at, round, utc). For `last_backup`, take
  the maximum parsed name from the listing without building sets.

### E8 [Minor] STILL OPEN (old "Draft snapshot clones the whole Workspace…", partly) — the disk check still clones the workspace with its undo stack
- Where: crates/bankstander/src/controller/save.rs:33 (`let Some(mut w) = ws.clone()`).
- Fixed part: drafts now keep `Session::snapshot()`, without undo or redo (drafts.rs:530;
  session.rs:381-395).
- Still there: `check_disk_for`, which runs on every focus regain and every save, clones the
  whole `Workspace`, up to `UNDO_STEPS` = 50 whole models (session.rs:133). That is cheap at
  today's file sizes and would grow with them.
- Fix: if the job's result only needs the files and edits, send `session.snapshot()`. If the
  undo history must come back, keep the stack on the UI side and merge it back in when the job
  returns.

### E9 [Minor] STILL OPEN (old "Small per-frame allocations in hot loops")
- Where:
  - crates/bankstander/src/ui/bank/grid.rs:186 and :209: `items.label(it.id)` and
    `format!("Item {}")` for each visible item, every frame.
  - swaps_state.rs:387-396: `visible()` lowercases every line name each frame while a filter
    is set, and runs `OptionsKind::of_line` for each line while a category is set.
  - ui/ground.rs:134-136: lowercases every hidden name.
  - herb_labels.rs:168-197: `classify` lowercases the name and scans 23 × 3 tree prefixes
    plus the herbs, for each visible item, every frame.
  - New: native_bus.rs:221-223 (`update_look`, called from `text_input::poll` each frame)
    clones the fonts-dir `String` twice and rebuilds `DialogLook` every frame.
- What: all of this is bounded by the rows in view or the list length, and egui runs frames
  only on input. As in the baseline it costs well under a millisecond.
- Fix (only if profiling ever shows it): memoise by (revision, filter, category) as
  `ItemSearch` does; cache the classified label per item id; update the look only when ppp,
  width or styles change.

### E10 [Minor] STILL OPEN (old review 4, "The add dialog keeps a second texture cache that reads PNGs on the UI thread")
- Where: crates/bankstander/src/add_dialog.rs:29 and :336-346 (`sprite`: `std::fs::read`,
  then decode, then `load_texture` on the UI thread). Also ui/bank/mod.rs:242 (`find_sprites`).
- What:
  - The first time each result row shows, its PNG is read and decoded synchronously.
  - Each texture is a second GPU copy of an icon that `Icons` may already hold.
  - Scrolling a long result list loads many new rows in one frame.
- Fix: draw through `Icons::texture` (background decode, one shared texture map) and drop
  `Sprites`.

## Old findings ruled, not raised again
- "Backups grow without bound by default": ruling 3 in
  docs/superpowers/rulings/2026-12-16-review-fixes-ledger.md says the default stays Forever.
  E7 notes what it costs.
- "Icon textures are never evicted": ruling 7, not changed (about 1–2 MB in practice). Still
  true at icons.rs:102.

## Old findings now FIXED
- Per-edit triple clone of the model: `Session::commit` (session.rs:717-741) does one
  `now.clone()` trial and moves it in with `mem::replace`. The old model becomes the undo step
  with no extra clone, and the edit sites go through this one path.
- Draft snapshot with the undo stack: `Drafts::offer` keeps `session.snapshot()`, without undo
  or redo (drafts.rs:527-531). The disk-check clone is left: see E8.
- Account refresh round trips (the main part of the old finding):
  - `discover`, `status_for` and `accounts_with_copies` use `stat_many`, one root command
    (rootfs.rs:85-145, 1018+).
  - The `CachedFs` per job takes out the repeated stats and listings (cache.rs).
  - Jobs that change files return the new status from the same shell (`with_status`,
    jobs.rs:233-251).

  The quadratic grouping is left: see E7.

## Checked, no finding
- Font atlas and zoom:
  - `set_fonts` runs only when fonts are installed or the font choice changes (app.rs:375,
    532-538), never per frame.
  - A native-ppp change only re-applies the text styles (app.rs:771-776).
  - Interface size goes through `set_zoom_factor` once per change (app.rs:866-872).
  - eframe is built without `default_fonts` (bankstander Cargo.toml:24-26), so egui's own
    Ubuntu, Hack and emoji copies are not shipped twice.
- Idle repaint:
  - Toasts repaint at their next fade time, and failed toasts never (session_bar.rs:382-391).
  - Drafts repaint once, when the 30 s timer is due (app.rs:454-463).
  - The text-input poll runs at 100 ms then 250 ms, and only while a native field is open
    (text_input.rs:463-512).
  - The session-bar measure repaints only when a measured value changes (layout.rs:98-105).
  - A drag repaints only while the pointer is down (grid.rs:268-270).
  - Insets are re-read about once a second, and only when a frame happens anyway.
  - No Java timers.
- Logs and toasts: the Results log is capped (`LOG_LEN`, jobs.rs:456), as is the toast stack
  (`MOST`, session_bar.rs:356). The desktop log rotates at 1 MB, keeping one old file
  (file_log.rs:12, 30-40).
- Swap list: rows out of view are skipped with their cached height, and only rows in view are
  laid out (swaps.rs:1442-1461). Dense rows use the same rect-visibility skip (swaps.rs:726-735).
  The hash per row each frame is cheap.
- Network:
  - Menus are checked at most once a day (menus.rs).
  - The item list is downloaded only when missing or unreadable (app.rs:131-140).
  - Old fonts are rebuilt once per start until it succeeds (app.rs:357-365).
  - Icons retry after 30 s, only when a frame asks for them, and queued icons no frame
    wants are dropped (icons.rs:20-25, 60-74).
  - Every fetch has a timeout (osrs-items lib.rs:23-43).
- Java: Typefaces are cached in a static map (AndroidUi.java:1161). The add dialog's bitmap
  map belongs to the dialog.
- `CachedFs` memory: it is bounded by one job (a few KB-sized files, plus listings), and is
  emptied at the game check.

## Not verified
- Real su latency per command, and the actual cost of the flush probe (E3) on the user's
  device.
- Frame times; nothing was profiled (read-only, no builds).
- Compressed savings for E1 and E2 are zlib/gzip estimates of the sections. Real APK deflate
  results will be close but not exact.

---

## Review 2 — "humans": readability, maintainability, simplicity, consistency, documentation

HEAD 517b94f. Read-only; nothing built or run. Baseline: Review 4 in
`docs/reviews/2026-12-16-full-review.md` (plus the Review 5 items that touch maintainability).
82 commits since 5a81ed8.

Totals: 0 Critical, 1 Important, 13 Minor.

## Verdicts

- **Readability.** Comments still explain why, and the controller split helps a lot: `ui/accounts/mod.rs`
  went from about 2,800 lines to 446. The problem is now `ui/widgets.rs`: 2,300 lines of production code
  (3,198 with tests), up from about 1,770, with 152 top-level items and no sections.
- **Maintainability.** `Controller` has typed clusters (`RemoveUndo`, `Deferred`, `StartReopen`, `Prompts`,
  `Results`). Two risks are new:
  - The app's persistent settings live in `herb_labels.rs` and in the fonts cache folder.
  - `App` keeps growing loose fields: about 40, with 8 for fonts and zoom.
- **Simplicity.** The Quill 8 face is still downloaded, built, saved, loaded and checked for staleness, but
  nothing draws with it. Test instrumentation is copied three times inside `widgets.rs`.
- **Consistency.** Error types are mostly typed: js5, menus and fonts share `Js5Error`; formats has
  `FormatError`. osrs-items and the editor still use `String` errors. Wording is consistent.
- **Documentation.** The README now matches the Accounts-home app. It is stale on the newest work:
  - It gives the old rule for the default Interface size.
  - It doesn't mention the versions prompt or the hold-before-dragging settings.
  - It says the cache folder is safe to delete, but it now holds settings.
  - `docs/todo.md` and two specs lag behind the code.

## Findings

### H1 [Important] NEW: User settings live in the cache folder, which the README says is safe to delete

- **Where:**
  - `crates/bankstander/src/app.rs:261-264` (`fonts_dir` → `herb_labels::load`)
  - `controller/mod.rs:345,389` (`Accepted::load(&fonts_dir)`)
  - `versions.rs:11-12` (`versions.txt`)
  - `herb_labels.rs:226` (`display.txt`)
  - `lib.rs:208-211` (Android: the `<app>/cache` dir)
  - `README.md:185-188`
- **What:**
  - `display.txt` sits in `<cache>/fonts/`. It holds Font, Interface size, both hold-before-dragging delays
    and the herb-label switches.
  - `versions.txt` sits there too. It holds the user's "Continue" answers for unknown file versions.
  - The folder is reached only through `fonts::fonts_dir(cache_dir)`. `menus::menus_dir` returns the same
    folder too.
  - The README says of that cache: "Deleting the folder is safe: each is fetched or built again."
- **Scenario:**
  - On the phone the folder is the app's Android cache dir. "Clear cache" in Android's app settings is
    common, and the OS may also clear it when storage runs low.
  - The user's font choice, Interface size and drag holds silently go back to the defaults.
  - Every accepted unknown version goes back to read-only, and the question is asked again.
  - On desktop, a user who follows the README and deletes the folder loses the same things.
- **Naming:** `fonts_dir` is used as "the app's settings folder" in `Controller` (`fonts_dir: PathBuf`,
  "Where Refresh fonts saves the built fonts"). The code reads wrong.
- **Fix:**
  - Keep `display.txt` and `versions.txt` in a settings folder outside the cache. On Android, next to
    `no_backup/drafts` and `last_account.txt`, which already avoid the cache. On desktop, beside `drafts/`.
  - Read the old location once as a fallback.
  - Name the path `settings_dir`.
  - Fix README:185-188.

### H2 [Minor] NEW (overlaps STILL OPEN Review 5 "herb-label settings can't be extended"): `herb_labels.rs` is the app's settings store, and it is parsed all-or-nothing

- **Where:** `crates/bankstander/src/herb_labels.rs:66-84` (`LabelSettings` now holds `bank_drag_hold`,
  `swaps_drag_hold`, `ui_scale` and `font`) and `:258-311` (`parse`).
- **What:** a module and a type named for herb labels own every display setting. Through them they import
  `widgets::DragHold`, `theme::FontChoice` and `layout::UI_SCALES`. `parse` returns `None` in three cases:
  - any unknown key;
  - any out-of-range value (`ui_scale=110`, a hold above 1000 is clamped, but `font=xyz` is not);
  - a file with fewer than the 4 original keys.
  `load` then returns the defaults for everything.
- **Scenario:** a later build adds one display key. Then:
  - the user runs an older desktop exe, which reads the file as corrupt;
  - Font, Interface size and both holds reset;
  - the next settings change overwrites the newer file.

  This risk grows with every setting added there, and four were added since the last review.
- **Fix:** move `LabelSettings` and its file I/O into a `display_settings.rs` (`DisplaySettings`), and
  leave `herb_labels.rs` with classification and painting. Ignore unknown keys, and keep the remaining
  keys when one value is out of range.

### H3 [Minor] NEW: Quill 8 is still downloaded, built, stored and checked, but never drawn

- **Where:**
  - `crates/osrs-fonts/src/lib.rs:20-30` (`Face::ALL` includes `Quill8`)
  - `fetch.rs:18`
  - `crates/bankstander/src/fonts.rs:22,36`
  - `ui/theme.rs:156` (`RsFonts::quill8`)
  - `definitions()` at `theme.rs:303-330` installs only `rs_plain11`, `rs_plain12` and `rs_bold12`
  - `ui/settings.rs:377,431` says so: "Quill 8 isn't one of them"
- **What:**
  - Each "Refresh fonts" downloads two more cache groups and writes `RuneScape-Quill-8.ttf`.
  - `fonts::outdated` (doc: "any face in use") also counts `quill8`. An old-build Quill 8 alone therefore
    triggers the start-up rebuild download (`app.rs:354`).
  - Tests have to fill `quill8` in 8 places.
- **Fix:** drop `Quill8` from `Face::ALL`, or from the app's fetch, together with the `RsFonts.quill8`
  field. Or at least leave it out of `outdated`. Update the module doc ("The four RuneScape interface
  fonts") and the theme spec (`2026-12-02-bankstander-theme-design.md:16`).

### H4 [Minor] NEW: The README is stale on the newest user-visible behaviour

- `README.md:167-169` says "until one is picked a window at least 2200 pt wide starts at 125 %". Since
  9dcc563, dc63327 and 517b94f, the default comes from the **monitor's** width in points at the system scale
  (`app.rs:832-860`, `layout.rs:155-158`). The window width is used only when there is no monitor size, and
  the default is decided once.
- The versions prompt isn't in the README at all. A file in a version the app doesn't know opens read only,
  asks once, and stays editable after "Continue"; "Not now" holds until "Edit anyway…"
  (`controller/versions.rs`, `session.rs:5-7`). A user who meets a read-only account after a game update
  has nothing to read about it.
- The Settings "Bank: / Swaps: hold before dragging (ms)" fields (`settings.rs:327-360`, 0 to 1000,
  0 = drag at once) aren't listed under README "Settings". `README.md:100`, "scrolling never moves anything
  (hold an item for a moment to drag it)", is false at 0 ms.
- **Fix:** update the Display bullet, add a "Files in a newer version" bullet under "How editing works",
  and add the hold settings.

### H5 [Minor] STILL OPEN (Review 4 "Docs process drift", recurred): `docs/todo.md` and the specs lag the code

- `docs/todo.md:18-20` lists "UX overhaul step 6 (density) … not started". The step 6 ledger
  (`docs/superpowers/rulings/2026-12-16-ux-step6-ledger.md`, last line "Plan complete") and commits
  a8d8b24..5f269e4 show it done.
- Much later work has no plan or todo entry: fonts and Noto Sans, Interface size, versions, the drag-hold
  settings and the root speed-ups. `todo.md:31-32` also claims "The specs describe the app as built".
- `docs/superpowers/specs/2026-12-02-bankstander-design.md:39` says an unknown version "turns editing off
  for that file only". It is now read-only with Continue or Edit anyway.
- The theme spec's crispness rule (`2026-12-02-bankstander-theme-design.md:72-77`, "nearest to the role's
  Noto Sans size") predates ef7f65e and dc63327: cap-height match within 15 %, not crisp when no whole
  scale fits.
- **Fix:** mark step 6 done, add a line for the follow-ups, and add "Superseded" notes to the two spec
  lines.

### H6 [Minor] STILL OPEN (Review 4 "Very large files"; Review 5 "widgets.rs one file"), and worse: `ui/widgets.rs` is 2,300 production lines

- **Where:** `crates/bankstander/src/ui/widgets.rs`: 3,198 lines in all, tests from line 2300, 152
  top-level items, no section markers. It was about 1,770 production lines at 5a81ed8.
- **Also large (production lines):**
  - `ui/swaps.rs` 1,762, which still holds `Edit`, `OptEdit` and `apply_edit` that `ui/bank/side.rs`
    imports;
  - `session.rs` 1,054;
  - `app.rs` 1,208;
  - `text_input.rs` 686;
  - `osrs-sync/src/ops.rs` 867 (2,788 with tests);
  - `rootfs.rs` 1,141.
- **Scenario:** gesture code, test instrumentation, dialogs, menus, chips and settings types (`DragHold` at
  :1790) all share one file. A change to drag timing means scrolling through the dialog code, and review
  diffs of unrelated widgets collide.
- **Fix:** `ui/widgets/{touch,chip,button,dialog,menu,drag,nav,slot}.rs` with re-exports. Move `DragHold`
  to the settings module (see H2).

### H7 [Minor] NEW / STILL OPEN (Review 4 `layout()` 117 lines): long functions

These are production functions of 80 lines or more, counted from `fn` to the closing brace:

- `ui/widgets.rs:2082` `menu`: 122 lines.
- `ui/bank/grid.rs:109` `grid`: 118 lines.
- `osrs-sync/src/ops.rs:435` `push_to`: 109 lines.
- `ui/bank/side.rs:272` `swaps_ui`: 108 lines.
- `app.rs:1097` `layout`: 105 lines. This one is STILL OPEN: it was 117, and it still mixes the compact
  and wide branches.
- `ui/session_bar.rs:366` `ui`: 99 lines.
- `ui/swaps.rs:1116` `show`: 93 lines.
- `ui/ground.rs:88` `ui`: 92 lines.
- `osrs-sync/src/delete.rs:169` `delete_account`: 87 lines.
- `ui/swaps.rs:947` `ui`: 84 lines.
- `ui/swaps.rs:1486` `line`: 83 lines.
- `ui/widgets.rs:1900` `drag_gesture_held`: 81 lines.
- `ui/bank/mod.rs:473` `draw`: 80 lines.

`osrs-fonts/src/ttf.rs:257` `write_bitmap_font` (264 lines) is a port of Scim.GG, so keep it as it is.

**Fix:** split `layout` into `layout_compact` and `layout_wide`, and split `menu` into placement and
drawing. The others can wait until they are next touched.

### H8 [Minor] NEW: `App` is collecting loose state again (about 40 fields)

- **Where:** `crates/bankstander/src/app.rs:152-236`.
- **What:** besides the 7 menus fields (STILL OPEN Review 5 `MenusState`) and the 3 item-list fields, the
  follow-ups added a fonts and zoom cluster of 8 fields: `fonts`, `fonts_ppp`, `zoom_set`, `auto_scale`,
  `auto_seen`, `fonts_rx`, `fonts_fetch` and `labels`. Three of them carry
  `cfg_attr(android, allow(dead_code))`. The rules that tie them together live only in comments on
  `ui_scale` (`app.rs:832-860`), which is a 12-line doc comment about egui pass numbers and zoom feedback.
- **Scenario:** the next display change (another zoom rule, a per-monitor default) edits 3 or 4 of these
  fields by hand. A missed `auto_seen` or `zoom_set` reset brings back the black-band or feedback bugs that
  the comments warn about.
- **Fix:** a `Display` struct (fonts, sizes, zoom and auto-scale, with `ui_scale`, `apply_zoom` and
  `zoom_keys` as methods) and a `MenusState`, so `App` reads as wiring.

### H9 [Minor] NEW: Test-instrumentation hooks are copy-pasted three times inside production widgets

- **Where:** `crates/bankstander/src/ui/widgets.rs:73-93` (`note_row_slot`), `:135-156` (`note_painted`)
  and `:203-218` (`note_chrome`). They are called from 16 production sites.
- **What:** each is a `cfg_attr(not(test), allow(unused_variables))` function whose `#[cfg(test)]` body
  repeats the same "(pass number, Vec) in egui temp data, cleared on a new pass" code, with its own
  `*_for_test` reader.
- **Fix:** one `#[cfg(test)]` helper, `fn file_for_test<T: Clone>(ctx, key, item)`, plus a reader. Keep
  the three call names.

### H10 [Minor] STILL OPEN (Review 4 "Test-only hooks"): `KEYS_MADE` counter inside the hot-path `name_key`

`crates/bankstander/src/swaps_state.rs:21` (`tests::KEYS_MADE.with(...)` inside a production function,
`#[cfg(test)]`-gated). It is unchanged. The other hooks moved: 26 of them now live in
`controller/test_hooks.rs`, which is fine.

### H11 [Minor] STILL OPEN (Review 4 "Duplicated selection state"): swaps selection is still index + clone + count

`crates/bankstander/src/ui/swaps.rs:246-250` (`selected`, `selected_line`, `selected_of`) and `:423-445`
(`settle` and `keep_selected` must run in order every frame). It is unchanged. `ui/bank/mod.rs:231` has
the same index-only `selected`.

### H12 [Minor] STILL OPEN (Review 4 "Hard-coded layout numbers"): the bank's two side-panel widths still disagree

`crates/bankstander/src/ui/bank/mod.rs:500` (`exact_size(340.0)`) vs `:133-134` (`inspector_width`
clamps 360..480). `:506` still has `0.45`, `200.0` and `100.0` inline. The swaps numbers are fixed: they
are now named `LIST_MIN`, `LIST_SHARE`, `PANE_W` and so on at `ui/swaps.rs:296-312`. `ground.rs:251`
(`/ 360.0`) and `widgets.rs:2248` (`min(360.0) - 16.0`) are new inline ones.

### H13 [Minor] STILL OPEN (Review 4 "Stringly-typed errors"): osrs-items and the editor still use `String` errors

19 sites (down from about 32). The leaf crates are now inconsistent:

- osrs-js5, osrs-menus and osrs-fonts share `Js5Error` (`MenuError` and `FontError` are aliases);
- osrs-formats has `FormatError`;
- osrs-items' `fetch_all` returns `Result<Vec<Item>, String>` (`osrs-items/src/lib.rs:218,240`), while its
  own icons have `IconError` (`:265`).

In the editor: `app.rs:131,143` (`load_item_db`), `bank_state.rs:63,118`, `ui/ground.rs:32`,
`ui/bank/mod.rs:36,63`, `session.rs:286`.

**Scenario:** the Settings item-list line can't tell "offline" from "the Wiki changed its format" without
matching text.

**Fix:** add an `ItemsError` in osrs-items next time it is touched.

### H14 [Minor] STILL OPEN (Review 4 README screenshot path), and wider: review-PNG tests write to three hard-coded task folders

- **Where:**
  - `app_ui_tests.rs:927` → `.superpowers/sdd/2026-12-02-bankstander`
  - `app_adaptive_tests.rs:1995,2042` and `app_versions_tests.rs:392` → `2026-12-16-followups`
  - `app_layout_tests.rs:1332` → `2026-12-16-ux-step6-density`
- **What:** `README.md:177-183` documents only the first folder, and only the `screenshots` filter. The
  folders are named after finished tasks, so they are leftovers of per-task review work.
- **Fix:** one `review_png_dir()` helper (for example `.superpowers/shots/`) used by every review-PNG test,
  and one README line with the filter that runs them all.

## Old findings in this area now FIXED

- **Review 4 [Important] README and sync-folder.md describe the "Sync screen".** FIXED. The README now covers
  Accounts, editing, Save, drafts, layout and keys (`README.md:90-175`). `sync-folder.md:5,40,41` use card
  menus. "Sync screen" is left only in the wording tests that assert it is gone. The `accounts.rs`,
  `removed.rs`, `rootfs.rs` and `build.rs` comments are clean (grep).
- **Review 4 [Important] `poll_job` 318-line match.** FIXED. `controller/poll.rs` has one handler per job
  kind, and no function in it is 80 lines or more.
- **Review 4 [Important] `AccountsScreen` god object.** FIXED. `controller/` has 11 submodules,
  `ui/accounts/mod.rs` is 446 lines, and the state clusters are typed: `enum RemoveUndo`
  (`controller/mod.rs:281`), `Deferred`, `StartReopen`, `Prompts`, `Results`, `JobSlot`.
- **Review 4 [Minor] Test-only hooks.** Mostly FIXED. The 26 controller hooks are in
  `controller/test_hooks.rs`. `KEYS_MADE` remains (H10).
- **Review 4 [Minor] Hard-coded numbers in swaps.** FIXED for swaps (named constants). The bank part is
  H12.
- **Review 4 [Minor] `todo.md` R10 and the old active plan.** FIXED then: the active plan is the
  2026-12-16 review fixes, and R10 is gone. It has since drifted again (H5).
- **Review 4 [Minor] "There is no CI (the repo has no remote)".** Verified still true: `git remote -v` is
  empty. `scripts/check.sh` and the opt-in hook are now documented (`README.md:74-77`).
- **Review 5 [Important] `AccountsScreen` is the controller.** FIXED (see above). The app-to-accounts
  import cycle is gone: `background::spawn` is used.

## Not checked

- `AndroidUi.java` (1,312 lines) and `docs/lessons.md` (last changed 928e41d) were not reviewed for
  content.
- No clippy or dead-code tool was run. Unused `pub` items were not audited.
- Function lengths come from a brace-matching script, so they are approximate to within a few lines.

---

## Review round 2: structure (architecture, API design, stored files, modularity)

Scope: HEAD 517b94f, 82 commits after the baseline review (5a81ed8). I only read code and ran nothing. The baseline is Review 5 in docs/reviews/2026-12-16-full-review.md.

Totals: 0 Critical, 1 Important (NEW), 12 Minor (5 NEW, 7 STILL OPEN). Old findings now FIXED: 3.

## Verdict

- **Layering.** The crates still depend one way: formats ← sync ← editor; js5 ← menus and fonts; items stands alone. No crate below the editor knows about egui.
- **Controller.** The baseline's biggest risk is fixed. `controller/` (about 3.8k lines in 11 files) owns jobs, the session lifecycle, prompts, Results and versions. `ui/accounts/mod.rs` is down to 446 lines. `background.rs` broke the old cycle where app and accounts imported each other.
- **Edits.** `Session::commit` is now the only way to make an edit. The `*_mut` accessors are test-only.
- **What remains.**
  - Version gating (the new feature in this range) is spread over four layers, and the write itself does not check it. That leaves one real gap (S2-1).
  - The app's stored settings files each follow a different compatibility policy, and two of them live in the Android cache folder.
  - The controller still imports its output types (`Toast`) from a UI module, which makes a new controller ↔ ui cycle.

## Old findings now FIXED

- **[Important] "Model edits stay correct only by convention"** is FIXED. `session.rs:717` `Session::commit` does the trial, compare, undo step, bump and count in one place. `swaps_mut`, `swaps_alt_mut`, `prefs_mut` and `push_undo` are `#[cfg(test)]`. `pub original` is replaced by `note_written` (`session.rs:276` region). All three views call `session.commit` (`ui/swaps.rs:223`, `ui/bank/mod.rs:436`, `ui/ground.rs:233`).
- **[Important] "`AccountsScreen` is the app's controller"** is FIXED.
  - `controller/{mod,jobs,poll,save,ops,prompts,report,toasts,versions,accounts}.rs` hold an egui-free `Controller` that `App` owns. Its job output reaches `App` through `Outcome`.
  - The state clusters are typed: `RemoveUndo`, `StartReopen`, `Deferred`, `JobSlot`.
  - The test hooks moved to `controller/test_hooks.rs`.
  - `ui/accounts/mod.rs` is 446 lines.
- **[Minor] "Four separate write-temp-then-rename helpers"** is FIXED.
  - The leaf crates no longer write their caches. The editor writes them through `osrs_sync::write_atomic`: `app.rs:145` for items.json, `menus.rs:115` for the menu index, `fonts.rs:82` for the fonts.
  - What is left: `menus.rs:58` writes `menus-checked.txt` with plain `std::fs::write`. That file is a cache, so this is harmless.

## Findings

### S2-1 [Important] NEW: the version rule is checked when Save starts, not when it writes. One Save path writes with no check at all.

- **Where:** `controller/save.rs:100` and `:107` (`resolve_conflict`), then `save_then` → `start_save` (`:188`) → `save_job` (`:207`) → `Session::save` (`session.rs:1022`) → `osrs_sync::save_profile` (`ops.rs:757`). None of these takes `&Versions` or reads the version on disk.
- **The rule:** "a game file now in another version than the one edited is never written over" (commits ba0d88d, 5a7ab69).
- **Where the rule is checked today:**
  - in the editor, by `Session::version_clash` and `merge_with_disk` during the disk check (`Conflict::merge`, `controller/mod.rs:186`);
  - in osrs-sync, only for push and restore (`push_data` `ops.rs:581-630`, `restore_to_game` `restore.rs:47-90`).
- **The gap:** when the user answers "Keep my edits" for a conflict with `clashes: None`, `resolve_conflict` saves straight away. That is the "can't be read to merge" or "the game's file is gone" case. The save does not re-read the file, but the dialog may have been open for any length of time.
- **Failure scenario:**
  1. The user edits swaps. The game writes a damaged or half-written entryswaps.dat, so Save asks "The game's version can't be read to merge…".
  2. With the dialog open, the game updates, runs and exits, and writes a clean version-2 file.
  3. The user presses "Keep my edits". `save_job` writes the version-1 model over the version-2 file.
  4. Nothing refuses, because `save_profile` and `write_to_game` know nothing of versions.
- **Smaller windows:** the same gap exists, about one frame wide, between a `DiskChecked` job and the `start_save` job that `disk_checked` starts (`poll.rs:496`).
- **Likelihood:** low, but this is exactly the invariant the last ten commits set out to guarantee.
- **Not covered by tests:** `app_versions_tests.rs:289` and `:311` cover only a clash already on disk when Save starts.
- **Fix: one rule, checked at the write, in osrs-sync.**
  - Give `write_to_game` and the folder branch of `save_files` a guard that refuses to overwrite a file whose on-disk bytes are not damaged and whose version differs from the bytes being written, unless the operation allows it.
  - Restore is the one operation that may change the version: it is the account's own earlier file.
  - `write_target` already reads the destination (`unchanged`, plus the backup), so the check costs no extra read.
  - Then push's "never changes a file's version" rule, save's rule and restore's exception sit in one place. Each caller passes its policy, for example `VersionPolicy::Keep` or `VersionPolicy::MayChange`, together with `&Versions`.
- **Minimum fix:** in `resolve_conflict`, when nothing is left to merge, go through `check_disk_for(ws, Check::Save(then))` instead of `save_then`.

### S2-2 [Minor] NEW: version gating is written four times, in four layers

- **Where:**
  - `osrs_sync::Versions::check` (`osrs-sync/src/versions.rs`);
  - inline copies in `push_data` (`ops.rs:586-623`), `restore_to_game` (`restore.rs:58-85`) and `with_name_of` (`accounts.rs:140-152`);
  - in `Session`: `read_only` (`session.rs:909`), `editable` (`:930`), `version_clash` (`:939`), the `one` test in `merge_with_disk` (`:584`), and the `other` / `editable` test in `apply_edits` (`:677`);
  - in the controller: `read_only_refusal` (`controller/versions.rs`).
- **The problem:** `Session` repeats `Versions::check` over the parsed model ("known OR accepted", with "clean" meaning `parse_any_version` succeeded) instead of calling it. The editor wraps `Versions` in `Accepted` (`versions.rs`) only to add file I/O.
- **Failure scenario:** a later rule change, such as also accepting a version that only differs in its header form, is made in `Versions::check`. `Session::read_only` keeps the old rule, so the editor offers edits that copy and restore then refuse, or the other way round. Today they agree only because both use `same_version`.
- **Fix:**
  - Have `Session` hold `osrs_sync::Versions` and derive `read_only`, `editable` and the merge test from `Versions::check` and `same_version` over the baseline bytes.
  - Keep `Accepted` as just the load and save of versions.txt.
  - Together with S2-1, the rules become: sync decides what may be written, `Session` decides what may be edited, and the controller only asks the question.

### S2-3 [Minor] NEW: settings files live in the cache folder (Android)

- **Where:**
  - `controller/mod.rs:389` (`Accepted::load(&fonts_dir)`), `app.rs:261-263` and `:540` (`herb_labels::load` / `save` on `fonts::fonts_dir(cache_dir)`);
  - `lib.rs:208-211`: on Android `cache_dir` is `<app data>/cache`.
- **The problem:** display.txt holds the display switches, drag holds, Interface size and the font choice. versions.txt holds the "Continue" answers. Both sit in `<app data>/cache/fonts/`.
  - Android may delete files in the cache folder when storage is low, and "Clear cache" in App info always does.
  - Drafts and `last_account.txt` were deliberately put in `no_backup` for exactly this reason (`drafts.rs:41-45`).
- **Failure scenario:** the user clears the app's cache to free space.
  - Every display setting and the Font choice go back to their defaults.
  - Every accepted version is forgotten, so files go read-only again and the question comes back. That is the safe direction, but it is surprising.
- **Smaller issue:** `fonts_dir` now doubles as the settings folder, under a misleading name (`Controller::fonts_dir` "Where Refresh fonts saves the built fonts", also used for versions.txt).
- **Fix:**
  - Add a `settings_dir` beside `drafts::dir_for` (Android `no_backup/`, desktop `%LOCALAPPDATA%\bankstander\`). Read the old location once as a fallback, as drafts already do with `old_dir_for`.
  - Pass that folder to the controller in place of `fonts_dir` for versions.txt.

### S2-4 [Minor] STILL OPEN (baseline "draft and herb-label files can't be extended compatibly"), now worse: three settings files, three compatibility policies

- **display.txt:** `herb_labels::parse` (`herb_labels.rs:273`, `:296`, `:304`, `:311`) returns `None` on any unknown key, any unknown value, or a `ui_scale` outside `UI_SCALES`. The whole file then becomes the defaults.
  - Since the baseline the file gained `bank_drag_hold`, `swaps_drag_hold`, `ui_scale` and `font`.
  - The test `ui_scale_is_saved_once_picked` pins this on purpose: `ui_scale=137` → `None`.
- **versions.txt:** `versions.rs:39-62` keeps the lines it doesn't read and writes them back. This is the right policy.
- **Drafts:** `drafts.rs:302` errors on an unknown key. The format bump to `bankstander draft 2` (`drafts.rs:37`) adds only an optional `opened` line, but a v1 build reads it as "not a draft this version reads". This is the scenario the baseline predicted.
- **Failure scenarios:**
  - **Display settings:** this developer runs several builds from different worktrees against the same `%LOCALAPPDATA%\bankstander`. Any build older than 2621f1d reads a display.txt holding `font=noto_sans` and falls back to every default. The first settings change in that build saves the defaults, so the newer build's Interface size, holds and font are lost.
  - **Future scale step:** a later build that adds a 175 % step resets every setting in all current builds.
  - **Drafts:** an older build ignores the v2 draft. If the same source is edited there, its draft has the same file name (`file_name_of`) and replaces the newer one.
- **Fix:**
  - One tolerant `key=value` reader for the app's own text files: unknown keys are kept on rewrite, and a bad value falls back for that key only.
  - Drafts: ignore unknown keys. Reserve the magic version for changes that are truly incompatible.

### S2-5 [Minor] NEW: the controller imports its output types from UI modules (a new controller ↔ ui cycle)

- **Where:**
  - `controller/mod.rs:30-31` imports `ui::session_bar::{Toast, ToastAction, ToastKind}` and `ui::theme::RsFonts`;
  - `ui/session_bar.rs:264` (`ToastAction::EditAnyway(crate::controller::VersionAsk)`) imports the controller back;
  - `fonts.rs:9` and `herb_labels.rs:43-44` (both modules at the crate root) depend on `ui::theme` and `ui::widgets::DragHold`.
- **The problem:** these are data types, not drawing code. `Toast::area()` is the only egui method on them. But the controller module doc says "Nothing here draws", while it cannot compile without `ui`, and the cycle is back in a new place.
- **Failure scenario:** a change to the toast widget (`Toast` carries egui `Id` logic and private fields) forces a recompile of the controller and can require edits there. Testing the controller on its own, without the UI module tree, stays impossible.
- **Fix:**
  - Move `Toast`, `ToastKind` and `ToastAction` (without `area`) into `controller/toasts.rs`, which already builds them, and have `session_bar` draw them.
  - Move `RsFonts`, `FontChoice` and `DragHold` into a small egui-free `settings` module (see S2-6).

### S2-6 [Minor] NEW: the app's settings type is `herb_labels::LabelSettings`

- **Where:** `herb_labels.rs:68-90` (struct), `:226-311` (file I/O), `:313-370` (egui install and paint).
- **The problem:**
  - `LabelSettings` now holds the drag holds, Interface size and font choice, which have nothing to do with herbs.
  - The module mixes RuneLite's label table, the settings file and egui drawing.
  - The controller's `Outcome.labels` (`controller/mod.rs:252`) relays the whole app settings under that name.
- **Failure scenario:** the next setting (for example a theme) is added to "herb labels" again, or a second settings file starts next to it with its own policy (see S2-4).
- **Fix:** add `settings.rs` (egui-free: struct, load, save, the tolerant reader). Keep `herb_labels.rs` for the table and painting.

### S2-7 [Minor] NEW: osrs-sync's report text names an editor button; `Report` merging is hand-rolled twice

- **Editor button in sync text:** `ops.rs:566` `unusable_text`: "not accepted yet (open the account and choose Continue)". The sync crate now knows the editor's UI flow and wording. The baseline accepted user-facing text in `Report`, but not an instruction about another crate's buttons.
  - Fix: return the structured `Unusable` in a `Subject`, and let the editor word the advice (`Subject::text` already takes a label callback).
- **Report merging:** `ops.rs:885-888` and `controller/jobs.rs:402-405` both concatenate a `Report` by hand: `lines` plus three counters.
  - Failure scenario: a fourth counter added to `Report` is silently dropped by the editor's `sync_op`, so a copy's partial failures show as success.
  - Fix: `Report::append(&mut self, other: Report)` in osrs-sync, and make the counters private, with accessors.

### S2-8 [Minor] STILL OPEN (baseline "No root has two forms")

- **Where:** `report.rs:244-256`. `NoRoot` is still `Err(Refused::NoRoot)` for save, restore, delete and copy_conflicts (`ops.rs:698`, `delete.rs:144` and `:172`). It is an `Ok` report with a `NO_ROOT` line for pull, push and removed (`ops.rs:405` and `:447`, `removed.rs:74` and `:113`).
- **Scenario:** unchanged from the baseline.
- **Fix:** unchanged from the baseline.

### S2-9 [Minor] STILL OPEN (baseline "removed-accounts.txt drops unknown lines")

- **Where:** `removed.rs:5-6` and `:57-65` (`set_removed` rewrites from parsed keys only).
- **Scenario:** unchanged. The file is shared between the phone and the PC.

### S2-10 [Minor] STILL OPEN (baseline "swap edit commands in a UI module"), now in all three areas

- **Where:**
  - `ui/swaps.rs:32-96` and `:220` (`Edit`, `OptEdit`, `apply_edit`), imported by `ui/bank/side.rs:16`;
  - `ui/ground.rs:32`, `:51` and `:70` (`add_ground_item`, `remove_ground_item`, `Op`);
  - `ui/bank/mod.rs:47-63` (`Op::apply`).
- **The problem:** the domain commands and their tests live in drawing modules. `session.rs` tests import `crate::ui::{swaps, bank, ground}` (`session.rs:1656-1825`).
- **Fix:** move them into `swaps_state.rs`, `bank_state.rs` and a `ground_state.rs`. Each becomes a thin `session.commit` call. This is mechanical work.

### S2-11 [Minor] STILL OPEN (baseline "widgets.rs is one file"), now worse

- `ui/widgets.rs` is 3,198 lines (2,337 at baseline), and `ui/swaps.rs` is 1,961.
- Same fix as the baseline: split `ui/widgets/` with re-exports.

### S2-12 [Minor] STILL OPEN (baseline "App holds two subsystems' loading state in loose fields")

- **Where:** `app.rs:168-170` (`db`, `db_rx`, `db_error`) and `:201-213` (7 `menus*` fields).
- **Fix:** unchanged: `MenusState` and `ItemsState`.

### S2-13 [Minor] STILL OPEN (baseline "add dialog keeps a second texture cache")

- **Where:** `add_dialog.rs:29` (`Sprites`), `:306` and `:338` (sync PNG read and decode on the UI thread).
- **Fix:** unchanged: draw through `Icons::texture(id)`.

(Also still open, low payoff: 16 `app_*_tests.rs` files in `src/` mounted through `#[path]` chains (`app.rs:1205`, `app_ui_tests.rs:1049`, `app_accounts_tests.rs:2437`). As the baseline advised, move them only alongside other work.)

## Checked and fine

- **Font build marker:** `osrs_fonts::is_current` treats a newer `BUILD_VERSION` as current, so an older build never rebuilds over a newer build's fonts.
- **menus.json and items.json:** format field and old cache still loads, as at baseline.
- **versions.txt:**
  - It keeps foreign lines.
  - Versions compare as numbers everywhere: `same_version` is used by sync, session and accounts. `accounts.rs:120` compares `u8`.
  - An accepted version must be all digits (`SwapFile::parse_any_version`), so a `key=value` line can never hold a newline or `=`.
- **Session construction:** every `Session::load` result reaches the UI through `Controller::replace` (`poll.rs:512-514`, which calls `set_accepted`) or through the draft path (`poll.rs:78`). A missed call fails safe (read only). Optionally, make `Session::load` take the `Versions`, so the call can't be forgotten.
- **Android bridge:** the bridge is narrow. `android.rs` is called only from `add_dialog`, `text_input`, `app` (`move_to_back`, `insets_px`) and `lib.rs`. `native_bus` is the only wire protocol, and Java and Rust ship in one APK, so the protocol needs no versioning. The controller, session and sync never reach the JNI layer.
- **Copy as one composite operation:** `controller/jobs.rs:390` (pull, then push) sits in the editor, not in osrs-sync. That is acceptable: osrs-sync's ops stay single-purpose, and the composite is only the editor's "Copy settings" flow. See S2-7 for its report merging.

## Not checked

- I did not trace the Java file (AndroidUi.java) or every `native_bus` message.
- I did not run tests, so S2-1 comes from reading the code path; no test exercises it. The other claims were checked against the code at the cited lines.
- I did not check eframe's own `app.ron` across eframe upgrades.

---

## Review round 2: "verify" (testability, observability, deployability, portability)

Scope: HEAD 517b94f. Read-only: no builds or tests were run. One check went beyond reading the code. I ran the NDK's `llvm-readelf` on the existing build output `target/aarch64-linux-android/release/libbankstander_android.so` (dated 16 Dec 22:38). Baseline: docs/reviews/2026-12-16-full-review.md, Review 6, plus the related items in Reviews 2 and 7.

Totals: 0 Critical, 3 Important, 9 Minor.

## Old findings in this area now FIXED

- **R6 [Important] Real wall-clock sleeps in session-bar tests.** No `thread::sleep` is left in any `app_*_tests.rs`. The only sleeps are in `test_support::wait_until` (a 5 ms poll), in production code, and in one rootfs sh test.
- **R6 [Important] Bare `#[ignore]` on 5 tests.** All 28 ignored tests now carry a reason string; `grep '#\[ignore' | grep -v 'ignore ='` finds none. README:77-80 lists the categories.
- **R6 [Important] Linux/macOS data in the temp folder.** `lib.rs:94-104` `data_root` uses `$XDG_DATA_HOME`, else `~/.local/share` (Linux) or `~/Library/Application Support` (macOS). It falls back to the temp folder only when `HOME` is missing. Unit tests at `lib.rs:106-133`; README:189-191 documents it.
- **R6 [Important] Atomic-write failure paths untested on Windows.** `fs.rs:885-933` adds tests for a read-only destination and a held-open destination (share mode without delete). Both show the old file is intact and the temp file is removed. There is also a folder-destination test on every OS.
- **R6 [Minor] File log rotation breaks when the file is held.** `file_log.rs:32-41`: a failed rename now removes the full file and logging carries on. Tested by `a_failed_rotation_keeps_logging`.
- **R6 [Minor] Time zones untested.** `ui/accounts/mod.rs:437-445` tests `last_saved` with a fixed +01:00 zone across the day boundary. `backup.rs:625` `old_local_names_resolve_to_utc` and a custom DST zone (`backup.rs:312-315`) cover legacy local-time names, so the old "not verified" note is settled.
- **R2 [Minor] The panic hook logs the message.** `lib.rs:42-70`: release builds log only the location, and the message only in debug builds. Unit-tested (`panic_text`).
- **R2 [Minor] .gitignore does not guard signing files.** `.gitignore` now has `*.keystore`, `*.jks` and `*.password`.
- **R7 #4 / R6 [Important] No check script.** `scripts/check.sh` (clippy -D warnings, tests, cargo deny, cargo apk check) and `scripts/install-hooks.sh` now exist. This is only partly fixed: see V-1.
- **Builds can't be told apart.** `BUILD_LABEL` (`lib.rs:40`, "v0.1.0 · <git>[-dirty]") is shown in Settings and tested in `app_ui_tests.rs:1064`.

## Findings

### V-1 [Important] STILL OPEN (R6 "No CI"): the check gate exists but nothing runs it, and it skips the Android build in a normal shell
- **Where:**
  - `scripts/install-hooks.sh` is opt-in. `git rev-parse --git-path hooks` gives `C:/Users/me/playground/osrs-sync/.git/hooks`, which has no `pre-commit`, and `core.hooksPath` is unset. So the hook is not installed in this repo or any of its worktrees.
  - `git remote -v` is empty, so hosted CI isn't possible.
  - `scripts/check.sh:29-34` runs `cargo apk check` only when `ANDROID_NDK_ROOT` is set. That variable exists only in the per-shell "Build" exports (README:258-268), so an ordinary shell skips the step.
  - `check.sh:20-25` likewise skips `cargo deny` when it isn't installed, and still ends with "All checks passed."
- **Failure scenario:** a change to `android.rs`, `restart.rs`'s Android path or the `cfg(target_os = "android")` code in `lib.rs` is committed from a plain Git Bash shell. Clippy and the 850+ tests are green, because none of that code compiles on the host. The break is found only at the next APK build.
- **Fix:**
  - Install the hook (run `scripts/install-hooks.sh` once), or set `core.hooksPath` to a tracked `scripts/hooks` folder.
  - In `check.sh`, when `ANDROID_NDK_ROOT` is unset but the default `$LOCALAPPDATA/Android/Sdk/ndk/26.3.11579264` exists, set up the env from a shared `scripts/android-env.sh`. That script would also serve as the R7 #5 "build-apk" script.
  - End with "passed (skipped: …)" rather than "All checks passed" when a step was skipped.

### V-2 [Important] NEW: the Android library is linked with 4 KB page alignment, so it won't load on 16 KB-page devices
- **Evidence:** `llvm-readelf -lW target/aarch64-linux-android/release/libbankstander_android.so` shows the alignment of all four `LOAD` segments as `0x1000`. The repo has no `.cargo/config.toml` and no `max-page-size` flag anywhere. The NDK is 26.3 (README:265), whose linker defaults to 4 KB on Android; r28 is the first to default to 16 KB.
- **Failure scenario:** Android 15+ devices can run with a 16 KB page size: Pixel 8 and later through the developer option, and newer devices that ship that way. On those, `dlopen` of the `.so` fails and NativeActivity closes at once, before the app's panic hook or logger exist. The user sees "Bankstander keeps stopping" and logcat shows only the system linker's error. A phone upgrade or a ROM change would brick the tool with no hint why. Android 16's 4 KB compatibility mode may hide this on some devices (unverified).
- **Fix:** add `.cargo/config.toml` with `[target.aarch64-linux-android] rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]`, or move to NDK r28+. Then check with `llvm-readelf -lW … | grep LOAD`, which should show `0x4000`. That check could become a step in `check.sh`, run after a release build.

### V-3 [Important] STILL OPEN (R6 "Android-only code untested"): the critical device paths have never been checked by an automated test or a recorded manual run
- **Where:** `docs/todo.md:21-24` still lists the device checks as open:
  - the APK starts from `bankstander-android`
  - drafts flush on pause
  - a hung root command ends the job with a timeout
  - the folder listing under mksh and toybox
  - Keep my edits after playing
  - Save, Copy settings and Restore on the root listing

  README:199-200 says "Tested with KernelSU Next" (only that root manager).
- **What the automated tests cover:** the `sh_*` root-script tests (`rootfs.rs:1383-2441`) run under Git Bash's `sh` and `dash`, with GNU coreutils. On the phone the shell is mksh with toybox. Some of that difference is handled in code but only exercised with GNU tools:
  - `stat %F` says "regular empty file" in GNU and "regular file" in toybox (`rootfs.rs:463-464`)
  - toybox `sync` ignores a file argument (`rootfs.rs:187`)
  - `restorecon` / `chcon -h` / `stat -c %C` are not exercised in tests at all
  - `pidof`, and `am force-stop` (`rootfs.rs:373, 1136`)
  - Magisk's and APatch's busybox paths (`rootfs.rs:201-203`)
- **Java side:** the JNI registration of `flushDraft` (`android.rs:35`) and `AndroidUi.java` are compiled only by the APK build. A signature mismatch shows up only at run time.
- **Failure scenario:** a toybox difference in the error text `stat` prints (the scripts match `*'No such file or directory'*` at `rootfs.rs:88, 322`) or in `%F` output makes every missing file read as "couldn't check". The design fails safe (no data loss), but on a device that differs this way every Save and Pull fails, and the user has no log without adb (see V-7).
- **Fix:**
  - Carry out the todo's device checklist once and record the outcome (device, Android version, root manager, date) in the README's Known limits.
  - Optionally run the `sh_*` tests under toybox and mksh: `toybox` builds on Linux, and Termux's or an emulator's `/system/bin/sh` would also work.

### V-4 [Minor] NEW: probable cause of the known flake `unsaved_edits_are_drafted_at_most_every_30_s` (`app_drafts_tests.rs:61-80`)
- **The test's assumption:** the second assertion ("not again within 30 s") holds only if the test sees the first draft less than 10 s of frame time after the writer was scheduled.
- **The real-clock dependency:** `App::keep_draft` (`app.rs:453-462`) spawns a thread to write the draft when `Offer::Due` fires at frame time T. The `wait_until` loop then adds 0.1 s of frame time per poll, and each poll includes at least a 5 ms sleep plus a kittest frame, until the file appears.
- **How it fails:** if the writer thread takes more than about 100 polls (about 0.5–1 s of real time on a loaded machine running 850 tests in parallel), the test first sees the draft at T+x with x > 10 s. `run_steps(200)` then reaches T+x+20 > T+30, a second `Offer::Due` writes the newer edit, and `assert_eq!(…, first, "not again within 30 s")` fails. The first check, `steps <= 310`, can fail the same way. This is not a product bug: real frames don't advance 0.1 s per 5 ms.
- **Fix:** hold the frame clock while waiting for the writer, as `wait_idle_still` (`app_ui_tests.rs:488`) already does. Set `h.input_mut().time = Some(now)` inside the `wait_until` closure, then advance the clock explicitly. Or record the frame time at which `Due` fired (a test hook on `Keeper`) and assert relative to it.

### V-5 [Minor] NEW: probable cause of the known flake in the `removed_scene` layout test (`app_layout_tests.rs:460-495`)
- **The sequence:**
  1. Remove runs as a job that returns `Job::Removed` without `with_status` (`controller/ops.rs:356-358`).
  2. `on_removed` pushes the Undo toast and returns `true` (`controller/poll.rs:405-406, 418`).
  3. `poll_job` then starts a `read_accounts` job (`poll.rs:94-97`).
  4. The test waits with `wait_idle` (`app_layout_tests.rs:477-478`), which runs the frame clock at 0.1 s per poll.
- **Why that breaks the test:** the Undo toast lasts `UNDO_FOR = 5.0` s of frame time (`ui/session_bar.rs` const). On a loaded machine, a status read that takes more than about 45 polls ages the toast out before `buttons_on_screen(h, "remove toast", &[undo])` runs, so the scene reports a missing button.
- **Fix:** use `wait_idle_still` there, as its doc comment (`app_ui_tests.rs:485-487`) says to for "tests that keep a toast across a job". Check the other layout scenes that wait for a job and then inspect a toast; `wait_idle_still` has only 9 uses.

### V-6 [Minor] NEW: successful root writes leave no log trace; only failures are logged
- **Where:**
  - osrs-sync logs only failed Results lines (`report.rs:200, 225, 232`), plus three rootfs lines: the flush method at `rootfs.rs:1005`, the deaf shell at `:806` and the namespace at `:929`.
  - Results (`controller/jobs.rs:445-458`) are kept in memory only, `LOG_LEN` entries, and are lost on restart.
- **Failure scenario:** the user reports "my swaps reverted yesterday". Neither logcat nor `log.txt` shows which Save, Push or Restore wrote which game file, or which backup was taken before it. Only the backup timestamps in the folder can be correlated, and those are UTC (`…Z`), while `log.txt` stamps are local time with no offset (`file_log.rs:54`).
- **Fix:**
  - Log one Info line per finished job: title, the written files by kind and key (never text), and the backup names.
  - Stamp `log.txt` lines with their offset (`%Y-%m-%d %H:%M:%S%:z`).

### V-7 [Minor] STILL OPEN (R6 "Phone-side diagnostics need adb")
- **Where:** README:288. Android logs only to logcat (`lib.rs:162-164`); `file_log` is desktop-only (`lib.rs:11-12`). Nothing in Settings shares or copies the log or the Results. Results labels are drawn with plain `ui.label` (`ui/settings.rs:202-219`); I did not verify whether egui's touch selection and clipboard work under cargo-apk.
- **Failure scenario:** a crash or a failing root step on the phone, away from the PC, leaves no trace the user can send.
- **Fix:** also write `log.txt` into the app's cache dir on Android, and add "Copy Results" / "Share log" in Settings. Logs never hold typed text, so this is safe.

### V-8 [Minor] NEW: the flush-method probe and its log line repeat in every job
- **Where:** `RootFs` is created per job (`controller/jobs.rs:75`), and `Shell.flush` starts as `None` (`rootfs.rs:963`). So the first write of each job probes the flush candidates again (`rootfs.rs:994-1006`) and logs "root writes flush with …" again. `RootState` is a static (`rootfs.rs:961`) that already caches what the namespace probe learned.
- **Impact:** logcat noise, plus a few extra root commands per write job. If one device answers the probe differently from job to job, the log shows it, but nobody would notice.
- **Fix:** keep the found `Flush` in `RootState` alongside the mount mode, and log it once per process.

### V-9 [Minor] STILL OPEN (R6 "Release/rollback story is informal")
- **Where:** `Cargo.toml:6-7` sets `version = "0.1.0"` and it has never been bumped, so every APK has the same versionCode. `BUILD_LABEL` now tells builds apart (fixed part). The README (236-288) still doesn't say:
  - to back up `%LOCALAPPDATA%\bankstander\signing`. Losing it means uninstalling, which loses the drafts in the app's `no_backup`.
  - that installing an older APK needs `adb install -r -d` once the version is bumped.
- **Fix:** add two README sentences, and bump the patch version for each APK that goes onto the phone.

### V-10 [Minor] NEW: check.sh doesn't run the only tests of the real root scripts
- **Where:** the `sh_*` tests (8, ignored) are the only tests that run the actual shell text of `rootfs.rs` and `rootshell.rs`. `check.sh` never runs them; R6 measured them at about 3 minutes.
- **Failure scenario:** an edit to a root script's quoting passes the hook, because the MemFs tests don't execute shell text.
- **Fix:** in `check.sh`, run `cargo test -p osrs-sync -- --ignored sh_` when `git diff --cached --name-only` touches `rootfs.rs` or `rootshell.rs`, or behind a `--full` flag.

### V-11 [Minor] NEW: the screenshot tests produce PNGs for a person to look at; nothing compares them
- **Where:** 13 ignored wgpu tests ("refresh the review PNGs"), whose output goes to git-ignored `.superpowers/sdd/…`.
- **Coverage today:** visual regressions are caught only by the geometry checks in the layout tests (`overflows`, `buttons_on_screen`, `small_targets`), which are good but don't cover colour, font or icon rendering.
- **Fix:** accept this as a design choice (the PNGs show game art and can't be committed). Optionally, compare a hash or perceptual diff against a local, uncommitted baseline.

### V-12 [Minor] NEW: Windows resizing and the default interface size are tested only against kittest's model of eframe
- **Where:** `app.rs:833-858` (`ui_scale`, the monitor-size path) and `app_adaptive_tests.rs:1735-1825`.
- **What the tests do and don't cover:** they simulate eframe's points-over-zoom sizing and set `monitor_size` by hand. The bug this fixed (a black band after a zoom change during a resize) came from egui-winit's zoom-change pass, which kittest doesn't run. The code also relies on egui-winit reporting `monitor_size` divided by the full pixels-per-point (zoom × native); I didn't verify that against the pinned egui-winit source. A change in that convention in an egui upgrade would give a wrong default size without failing any test.
- **Fix:**
  - Add a short manual check to the todo: a 2560 px monitor at 100 % and 125 %, drag across 2200 px, maximize and restore, and move to a second monitor.
  - Pin the convention with a comment naming the egui-winit version and function it depends on.

## Portability notes (no finding)

- **Number formats:** `count_label` (`app.rs:115-126`) groups digits with U+00A0 regardless of the system locale, which is deterministic and tested (`app.rs:1287-1290`). Dates use chrono's English month names, consistent with the English UI.
- **Backup names:** UTC with a `Z`; legacy local-time names are mapped through the device zone and are DST-aware (tested).
- **Root-script text matching:** the `stat` error text matches English messages. Bionic and toybox don't localise, and the listing script sets `LC_ALL=C` (`rootfs.rs:422`). The two single-path checks (`rootfs.rs:88, 322`) don't set it. A mismatch would fail safe ("couldn't check"); for consistency, prefix those with `LC_ALL=C`.
- **Non-UTF-8 paths:** `shell_path` (`rootfs.rs:41-46`) refuses non-UTF-8 paths before any root command, so R6's `to_string_lossy` concern reduces to display only.
- **Windows GNU toolchain:** pinned (`rust-toolchain.toml`, 1.100.1, host left to rustup). The cdylib crate split keeps host builds from exporting too many symbols.
- **Android API levels:** min 26 and target 34 (`bankstander-android/Cargo.toml`), fine for sideloading. Configuration changes are handled in place, and an Activity re-created in a live process restarts the app after drafting (`lib.rs:166-196`, `restart.rs` with tests).
- **Test isolation:** test scratch folders are keyed by tag and process id, so two concurrent `cargo test` runs (as during this review) don't collide.

## Not checked

- No tests run; flake mechanisms V-4 and V-5 are inferred from the code (the timings are plausible, not reproduced).
- V-2: I did not inspect the APK's zip alignment or `extractNativeLibs`, nor confirm Android 16's 4 KB compatibility behaviour on a device.
- egui-winit's `monitor_size` convention (V-12), and whether Results text can be selected and copied on Android (V-7).

---

## Review 2, area "user": UX, accessibility, i18n, fitness, DX, compliance

HEAD 517b94f. I read the code and the follow-up screenshots in
`.superpowers/sdd/2026-12-16-followups/` (the `*-fontfix`, `version-*` and `settings-*` shots).
I built and ran nothing. Baseline: Review 7 in `docs/reviews/2026-12-16-full-review.md`.

Totals: 0 Critical, 0 Important, 18 Minor (13 NEW, 5 STILL OPEN).

## Verdicts

- **UX: good.** The defaults are sensible:
  - Drag hold is 250 ms on touch, 0 with a mouse. A gold ring shows when an item is armed, and the hold can be set from 0 to 1000 ms per screen.
  - Interface size defaults to 125 % on a monitor at least 2200 pt wide (in points at the system scale), otherwise 100 %. The choice is made once per run and never changes on resize. I checked the arithmetic against egui-winit 0.35: `monitor_size` is in points at the current zoom, so multiplying by the zoom factor gives the right width.
  - Keep backups defaults to Forever.

  Error messages improved since round 1: save refusals now name the text, the character and the place, and root failures start with "Root access failed:". The weak points are the wording of the version question and settings that do nothing on a mouse desktop.
- **Accessibility: adequate on the desktop, limited on the phone.** Contrast is good and covered by tests. I computed the pairs again:
  - TEXT on PANEL is 9.7:1. MUTED is ≥4.5:1 on the plain fills, and LABEL is used on hover.
  - GOLD on the sunken cells is ≥3:1, and on SELECTED_FILL it is 4.8:1.
  - SLOT_LIGHT on PANEL is 1.8:1. That is decorative and acceptable, since the sprite is the content.

  The gaps:
  - Keyboard and screen-reader users can't open context menus or reorder anything.
  - Several custom-painted focusable widgets show no focus ring.
  - Swap rows are announced without their content.
  - Android ignores the system font size and has no Interface size.
  - TalkBack is still not supported (documented).
- **Internationalization: fine for a single-user English tool.**
  - Strings are inline. Plurals are handled. Dates are ISO or 24 h. Thousands are grouped with a no-break space.
  - Windows-1252 is enforced when text is typed and again at save.
  - Glyphs the RuneScape faces lack fall back to Noto Sans and Noto Emoji.
  - RTL text does not apply.
  - Nits: the entry-time message says "Windows-1252", and a card's date has no year.
- **Fitness for purpose: good.** Live editing per account with a backup before every write works, and so do drafts, undo, three-way Keep my edits, copy to other accounts on the same device, Backups/Restore and the version gate. The phone layout comes first: bottom navigation, 48 dp controls and hold-to-drag.
  - Copy still replaces all three files.
  - Copying between PC and phone is an explicit non-goal (UX overhaul spec, "Non-goals"), so it is not a finding.
- **Developer experience: OK for the owner, hard for anyone else.**
  - Improved: `scripts/check.sh` and an opt-in pre-commit hook exist, the toolchain is pinned, and the README describes the current app.
  - Still open: there is no remote, no committed APK build script, and the README's setup is specific to this PC.
- **Compliance: good.**
  - Licences: Noto Sans/Emoji (OFL) and emoji-icon-font (MIT) are bundled with their notices. RuneLite, Hydrox6, Scim.GG and the MinGW runtime are credited in the generated `THIRD-PARTY-NOTICES.txt`, which the app shows.
  - Data attribution: the Licences dialog now starts with "Item data: OSRS Wiki (CC BY-NC-SA 3.0). Item icons and herb labels: RuneLite."
  - Jagex content: none is tracked (`git ls-files` holds only scrubbed fixtures and the three bundled fonts). The RuneScape fonts and menus are built on the device from OpenRS2.
  - One gap in protecting screenshots that contain game art (U10).

## Findings

### U1 [Minor] NEW: the version question doesn't say what either answer does, and names files three ways
- **Where:** `crates/bankstander/src/controller/versions.rs:20-26` (`VersionAsk::lines`), `:73`, `:88`; `crates/osrs-sync/src/versions.rs:36-41` (`Format::name`); `crates/bankstander/src/ui/accounts/mod.rs:68` ("settings file").
- **What:** the dialog reads "This menu swap file is version 2; Bankstander knows version 1. It reads cleanly. Edit it anyway? A backup is made before every save." with the buttons Continue and Not now (screenshot `version-ask-412x915-rs.png`).
  - "Continue" is saved in `versions.txt` for that file kind and version, for every account, now and in later runs (`version_answered`). The dialog doesn't say so.
  - It doesn't say that "Not now" leaves the screens read only until "Edit anyway…".
  - It doesn't say which account's file it is.
  - The same file is called "menu swap file" in the dialog, "entryswaps.dat" in the strip just above it, and "settings file" or "preferences2.dat" elsewhere.
- **Scenario:** after a game update the user taps Continue for their main account, thinking it applies to that one file. Later, the alt's files in the same version open editable with no question. Nothing is lost, because of the backups, but the user made a decision they didn't know they were making.
- **Fix:**
  - Name the file the way the strip does ("entryswaps.dat is version 2…").
  - Add "Continue applies to every account's entryswaps.dat in version 2, from now on. Not now: read only until you choose Edit anyway…".
  - Use one name per file across the dialog, the strip, the toasts and the cards.

### U2 [Minor] NEW: on Android, text can't be made larger (system font size ignored, no Interface size)
- **Where:**
  - `crates/bankstander-android/Cargo.toml` `config_changes` includes `fontScale`, and nothing reads it (a grep for `fontScale|font_scale` finds nothing).
  - `crates/bankstander/src/ui/settings.rs:361-374`: Interface size is `#[cfg(not(target_os = "android"))]`.
  - `app.rs:865`: `apply_zoom` is desktop only.
- **What:** egui on Android scales only by density (Display size). The accessibility setting "Font size" has no effect, and the app offers no size of its own on the phone.
- **Scenario:** a user with low vision raises Android's font size to 130 %. Every other app grows, but this one doesn't. The only way to enlarge it is Display size, which changes the whole system.
- **Fix:** offer Interface size on Android too (zoom over the density), or read `Configuration.fontScale` through the existing JNI helper and apply it as the default zoom.

### U3 [Minor] NEW: keyboard and screen-reader users can't reach menu-only actions or reorder anything
- **Where:**
  - `crates/bankstander/src/ui/widgets.rs:2082-2121` (`menu`): a `choose_option` menu opens only on a secondary click or a held touch. No key opens it; Enter or Space only toggles ⋯ and dropdown menus.
  - Actions that exist only in such menus: bank item "Use as tag icon", "Duplicate" and "Remove" (`ui/bank/mod.rs:200-207`); tag "Rename", "Change icon" and "Delete" (`:183-190`); swap line menu entries other than Delete.
  - Reordering is drag only: option order (`ui/swaps.rs:1149-1158`, the ≡ handle, `Sense::drag`), tag order and grid placement (`ui/bank/grid.rs:61-63`, `:215-218`).
- **Scenario:**
  - On the desktop with Narrator, or a keyboard only: the user can't remove an item from a bank tag or rename a tag.
  - They can't make "Bank" the left-click option of a line except by removing options and adding them back in order. That is awkward, and the option list doesn't say it is a way to reorder.
  - Under WCAG 2.5.7 (dragging movements) and 2.1.1 (keyboard), these are gaps.
- **Fix:**
  - Open the focused widget's `choose_option` menu with Shift+F10 or the Menu key.
  - Add "Move up", "Move down" and "Make left-click" entries to the option row's menu.
  - Add "Move tag up" and "Move tag down" to the tag menu.
  - Optionally, arrow keys move the selected grid item.

### U4 [Minor] NEW: several focusable widgets show no focus ring
- **Where:** the widgets below are focusable (`Sense::click()` and `click_and_drag` include FOCUSABLE) but never call `widgets::focus_ring`. Every other control does (`widgets.rs:443-455`).
  - bank tag cells: `ui/bank/grid.rs:36-45`
  - the "New tag" cell: `:71-90`
  - bank grid items: `:189-197` (desktop)
  - Ground items rows: `ui/ground.rs:261`
  - item picker rows: `ui/picker.rs:207`
  - the option row's ≡, eye and ✕: `ui/widgets.rs:571-582`
- **Scenario:** a desktop user presses Tab from the search field on Bank. Focus moves through the tag strip and grid cells, but nothing on screen shows where it is. Enter then opens an item's swaps without warning (WCAG 2.4.7).
- **Fix:** call `widgets::focus_ring(ui, &resp, rect)` in `paint_bank_cell`'s callers, in the ground and picker rows and in `option_row`. Extend the existing `focus_ring_draws_only_when_focused` test to a sweep over these widgets.

### U5 [Minor] NEW: a swap row is announced as "Edit <name>" only
- **Where:** `crates/bankstander/src/ui/swaps.rs:1682` (`dense_row`).
- **What:**
  - The accessible name leaves out the options, which one is the left-click, the context (Item, Bank · Deposit, Shop · Buy) and whether the row is selected (`labeled`, not `selected`).
  - Several lines often share a name. The screenshot `swaps-1920x1080-ppp125-rs-review-fontfix.png` has four "Battlestaff" rows.
- **Scenario:** an NVDA user hears "Edit Battlestaff, button" four times in a row and can't tell which one is the bank withdraw line.
- **Fix:** name the row "<name>, <context>: <left-click> first, then <n> more" (or list the options), and use `WidgetInfo::selected` with the selection state.

### U6 [Minor] NEW: the default font is soft (uneven pixels) at the most common Windows scales, and the 125 % default lands on that case
- **Where:**
  - `crates/bankstander/src/ui/theme.rs:198-203` (`rs_cap_px`: no crisp size within 15 %, so it uses Noto's exact cap height) and `:216-219` ("a little soft at 125 % and 150 %").
  - `ui/layout.rs:162-168` (`auto_scale`).
  - `FontChoice::RuneScape` is the default (`theme.rs:144-147`).
- **What:**
  - A pixel face draws crisply only when one font pixel is a whole number of screen pixels.
  - At Windows 125 % (ppp 1.25), body text gets capitals of 13.4 px from a face whose capitals are 10 font pixels tall. That is 1.34 screen pixels per font pixel, so strokes come out 1 or 2 px wide unevenly. Visible in `swaps-1920x1080-ppp125-rs-review-fontfix.png`: "Withdraw", "Deposit-5".
  - At 100 % system scale on a monitor ≥2200 pt wide, `auto_scale` picks 125 %. Every text was sized crisp at 1.0 and is then zoomed by 1.25, so the default lands on the soft case too.
  - Herb slot labels at ppp 1.25 are Plain 11 at scale 1: 8 px capitals, about 7 pt on screen (`bank-1920x1080-ppp125-rs-review-fontfix.png`). That matches the game, but it is at the edge of legibility.
- **Scenario:** on a 1440p monitor, or a laptop at 125 % scaling, a first start shows all text in an unevenly rasterized pixel font. It is less readable than Noto Sans, and the user isn't told that Noto Sans would be sharper.
- **Fix, one of:**
  - Compute `rs_sizes` from the effective ppp (`native_ppp × zoom`) so that a crisp size is chosen per zoom, giving up the exact Interface-size factor for the RuneScape faces.
  - Or, at a fractional effective ppp with the font left at its default, use Noto Sans and say why in Settings ("RuneScape is crisp at 100 % and 200 %").
  - Or make the wide-monitor default 100 % with RuneScape, or 125 % with Noto Sans.

### U7 [Minor] NEW: on a mouse-only desktop, Settings shows two drag-hold settings that do nothing
- **Where:** `crates/bankstander/src/ui/settings.rs:416-417` (shown on every platform); `ui/widgets.rs:1786-1788` ("A mouse never waits"); `:1902-1913`.
- **What:** "Bank: hold before dragging (ms)" and "Swaps: …" have their own number field, help line and "0 = drag at once; swipe on empty space to scroll." With a mouse they have no effect (screenshot `settings-1920x1080-ppp125-rs-review-fontfix.png`).
- **Scenario:** a desktop user sets 0 or 1000 and sees no difference, then wonders whether the setting or the app is broken.
- **Fix:** show these only when `widgets::touch_screen(ctx)` is true, or add "(touch screens only)" to the title.

### U8 [Minor] NEW: the herb label length switch has no label and no accessible group name
- **Where:** `crates/bankstander/src/ui/settings.rs:415`: `widgets::segmented(ui, &mut s.length, &[(Short, "Short"), (Medium, "Medium")])`. Font and Interface size use `segmented_named` with a title; this one has neither.
- **Scenario:** sighted users see a lone "Short | Medium" under the checkboxes. A screen reader reads "Short" and "Medium" with no context.
- **Fix:** add a "Label length" title, and use `segmented_named(…, |l| format!("Label length {l}"))`.

### U9 [Minor] NEW: README drift in the defaults and keys
- **Where:**
  - `README.md:167-169`: "until one is picked a window at least 2200 pt wide starts at 125 %". The code uses the monitor's width in points at the system scale (`app.rs:843-859`, commit 517b94f); the window's width is only a fallback.
  - `README.md:121-122` "Desktop keys" leaves out Ctrl+= / Ctrl+- / Ctrl+0, Ctrl+Shift+Z, and the arrow keys, Enter and Delete in Swaps.
  - `README.md:177-183` names only `.superpowers/sdd/2026-12-02-bankstander/` as the screenshot folder. The current shot tests write to `2026-12-16-followups/` and `2026-12-16-ux-step6-density/` (`app_adaptive_tests.rs:1995`, `app_layout_tests.rs:1332`, `app_versions_tests.rs:392`).
- **Fix:** update the three paragraphs.

### U10 [Minor] NEW: screenshots with game art are kept out of git only by an untracked nested `.gitignore`
- **Where:**
  - The tracked `.gitignore` has no `.superpowers/`.
  - `git check-ignore` shows the follow-up PNGs are ignored by `.superpowers/.gitignore` (`*`), which ignores itself and is untracked (`git ls-files .superpowers` is empty).
  - The shot tests write there (see U9). README:181-183 says the folder is git-ignored and "must exist".
- **Scenario:** in a fresh clone, or a new worktree made from a clean checkout, the developer runs `mkdir -p .superpowers/sdd/...` as the README says, then the screenshot tests. The PNGs contain RuneScape item sprites and the game's fonts. A later `git add -A` or `git commit -a` would commit Jagex art, against the "never shipped" rule.
- **Fix:** add `.superpowers/` to the tracked root `.gitignore`. Optionally, have the shot helpers create their folder.

### U11 [Minor] NEW: on first run, Font says "RuneScape" but every text is Noto Sans until the user finds Refresh fonts
- **Where:** `crates/bankstander/src/app.rs:349-353` ("Fonts never built are left to 'Refresh fonts'"); `ui/settings.rs:396-398`.
- **What:** the item list downloads by itself at start, but the fonts and menus never do. The only hint is a muted line in Settings. The decision not to download unasked is reasonable.
- **Scenario:** a new user never opens Settings and never sees the look the app is designed around, or the game menus for New swap.
- **Fix:** a one-time toast or Accounts banner: "Build the RuneScape fonts and game menus from the game cache (about N MB)? [Build] [Not now]".

### U12 [Minor] NEW: a card's "Last saved 12 Dec" has no year
- **Where:** `crates/bankstander/src/ui/accounts/mod.rs:79` (`%-d %b`).
- **Scenario:** an account last saved in December of last year reads "Last saved 12 Dec", as if it were this month.
- **Fix:** add the year when it isn't this year (`%-d %b %Y`).

### U13 [Minor] NEW (by design, noted): phone touch targets under 48 dp in the bank grid and chip rows
- **Where:** `ui/bank/grid.rs:151-152, 184` (cell = width/8 − GAP; the hit area is the cell plus GAP/2); `ui/theme.rs:91` (`TOUCH_ROW` = 40).
- **What:** on a 412 dp phone the grid cells are about 38 dp and their hit areas about 41 dp (`bank-412x915-rs-review-fontfix.png`). Chips and filter pills have 40 dp bands.
- **Assessment:** this follows the game's 8-column bank and is a recorded ruling, and the hit areas are as large as the layout allows. No change asked. If mis-taps are reported, offer 6 columns when Compact.

### S1 [Minor] STILL OPEN (old 7.1, jargon part only): the entry-time refusal says "Windows-1252"
- **Where:** `crates/bankstander/src/swaps_state.rs:432` ("“→” can't be used: the game's files only hold Windows-1252 text."); the bank and ground notes are similar (`ui/bank/mod.rs:723` test).
- **Fix:** "… the game can't store this character (letters, digits and common punctuation only)."

### S2 [Minor] STILL OPEN (old 7.2): no screen reader on the phone
- **Where:** README "Known limits".
- **What:** AccessKit is desktop only (`crates/bankstander/Cargo.toml` comments). This is unchanged and documented.

### S3 [Minor] STILL OPEN (old 7.4, the remote part): no off-machine copy of the repo
- **What:** `git remote -v` is empty, and README:74 says "the repo has no remote". `scripts/check.sh` and the hook did fix the "nothing enforces the checks" part.
- **Fix:** add a private remote.

### S4 [Minor] STILL OPEN (old 7.5): setup is specific to this PC and the APK build is README prose
- **What:** there is no committed `scripts/build-apk.sh` (`git ls-files` has none). README:255-267 is a list of exports to paste per shell. The JDK, NDK and `C:\Android` paths and the `ANDROID_SDK_HOME` note are this PC's. README:56 says "On this PC `~/.bashrc` already does so".
- **Fix:** commit `scripts/android-env.sh` (sourced, with `LOCALAPPDATA`-based defaults that can be overridden) and `scripts/build-apk.sh`, and have check.sh source the env file when it exists.

### S5 [Minor] STILL OPEN (old 7.7): Copy settings always replaces all three files
- **Where:** `crates/bankstander/src/ui/accounts/dialogs.rs:31` ("Swaps, shift-click swaps, bank tags and ground items (all three files) go to:"). There is no per-file choice.
- **Scenario:** the user wants their main's menu swaps on an alt but not the main's bank tags, or the main's other client settings in preferences2.dat. Copy overwrites the alt's tags. The backup keeps them, but recovering them means Restore, which also rolls back the swaps.
- **Fix:** add a tick per file (Swaps / Shift-click swaps / Bank tags, ground items and client settings) in the Copy dialog. The op already works per `FileKind`. Also from old 7.7: on the PC, Force close is still phone only (by design).

## Old findings in this area now FIXED

- **7.1 (save refusal names nothing):** fixed.
  - `session.rs:44-58` (`error_text`) gives "Can't save: the bank tag "Zz→tag" has a character the game can't store (→)". The log still uses the neutral `error_kind`.
  - Entry-time checks exist (`swaps_state.rs:429-433`, bank and ground).
- **7.3 (terse su strings):** fixed. `rootfs.rs:300-310` prefixes every root failure with "Root access failed: ", and `report.rs:292-300` says the time-out and full-storage cases plainly.
- **7.4 (no check enforcement):** fixed. `scripts/check.sh` runs clippy -D warnings, the tests, cargo deny and apk check, and `scripts/install-hooks.sh` installs the pre-commit hook. The missing remote stays open (S3).
- **7.6 (no Wiki/RuneLite attribution):** fixed. `ui/settings.rs:183` `ITEM_DATA_LINE` is shown first under Licences.
- **Review 4's stale README "Sync screen" (onboarding docs):** fixed. The README now describes Accounts, the editing model, drafts, layouts and keys. Remaining drift is in U9.

## Not checked

- Real TalkBack, NVDA or Narrator output. I judged the accessible names from the `widget_info` calls only.
- Device ergonomics on a real phone. Touch sizes come from the code and the 412×915 shots.
- Build times. I didn't build (rules); the README says about a minute warm for the tests.
- Jagex's terms of use.
