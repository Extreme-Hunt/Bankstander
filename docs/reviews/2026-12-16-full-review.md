# Whole-codebase review, 2026-12-16

Seven parallel reviewers, one per concern group, over branch worktree-editor-design at 5a81ed8. Totals: 0 Critical, 13 Important, 51 Minor. The per-group reports follow unchanged.

---

## Review 1 — "Does it work?" (correctness, robustness, concurrency, data integrity)

Scope: whole workspace as of 5a81ed8. Went deep on osrs-formats (prefs, swaps, tags), osrs-sync (fs, rootfs, rootshell, ops, backup, restore, retention, synced, delete, accounts), and the editor's session, drafts, save and disk-check jobs. `cargo test -p osrs-formats -p osrs-sync`: 261 passed, 0 failed. One suspected bug was confirmed with a throwaway test in a scratch copy outside the repo. No repo files were changed.

## 1. Verdicts

- **Correctness.** Very good. The binary format code checks bounds, refuses data it doesn't understand (a parse failure locks the file, and a locked file is never written), and round-trips the fixtures byte for byte. I found one confirmed logic bug: after you hide a ground item and then unhide it on a fresh account, the editor thinks there are unsaved edits but counts zero changes. There is also one inconsistency: the sync's "looks damaged" check is stricter than the editor's own swap-file parser.
- **Robustness and error handling.** Excellent. "Missing" is kept apart from "couldn't check" at every step, including over `su`. Errors are reported, not swallowed. The remaining `let _ =` and `unwrap_or_default` calls are on display-only or best-effort paths, and their comments say so.
- **Concurrency.** Sound. Every job result is checked against the session's revision, there is one job slot, the quiet check is dropped when a job starts, and the draft keeper always takes its locks in the same order (write, then state). Window close waits for running jobs. I found no race that loses edits. The only gap is the window between the "is the game running?" check and the write, which can't be closed.
- **Data integrity.** Strong. Every write goes to a temp file and is renamed into place (on the desktop, and over `su` on the phone). Files are backed up before they are overwritten, and a failed backup stops the write. Backups never overwrite each other, and retention never deletes a backup the current operation made or relies on. Restore and push read and check every source file before writing anything. The weak spot is "Keep my edits" in the conflict dialog: it replaces the whole file, so changes the game made to other settings in that file are lost (they are still in the backup).

## 2. Findings (most severe first)

**[Important] "Keep my edits" replaces the whole file and drops the game's other changes** — `crates/bankstander/src/ui/accounts/mod.rs:1046-1090` (`conflict_confirm` / `resolve_conflict`) → `Session::save` → `Session::encode` (`session.rs:660`)
- Scenario: on the PC, you open an account and edit bank tags while the game runs. Save is refused, so you close the game. On exit the game writes preferences2.dat, which holds about 500 client settings, maybe including a tag or layout change made in-game. You press Save. The disk check finds that the file changed and has your edits, and asks "Keep my edits / Use the game's". Choosing "Keep my edits" writes the session's whole preferences2.dat, which was read before the game wrote. Every setting the game changed in that session is silently undone. The same happens with entryswaps.dat when you rearrange a menu in-game.
- The backup made before the write keeps the game's version, so nothing is lost for good. But the dialog doesn't say this, and most users won't think to restore from a backup.
- Fix: merge three ways instead of choosing a side. The session already has all three versions: the baseline it read, the user's edited model, and the file on disk now.
  - preferences2.dat: apply the user's changes to the disk version, by record key plus the kind-3 tail (bank tag keys 0x0565–0x05b3 and the hidden ground item list).
  - Swap files: merge by line (by `same_menu`).
  - Ask only when the same record or line changed on both sides.
- Minimum fix: the dialog should say "Your edits replace the whole file; the game's other changes to it go into a backup."

**[Important] The sync calls a swap file "damaged" when the editor reads it fine (CRLF, BOM)** — `crates/osrs-sync/src/ops.rs:200-208` (`looks_damaged`) vs `crates/osrs-formats/src/swaps.rs:128-140` (`SwapFile::parse`)
- `SwapFile::parse` accepts a header of `1\r` (CRLF line endings), a UTF-8 BOM (`decode` sniffs the BOM), and a missing final newline. This is deliberate: plan 2026-12-02 item 5, "hand-edited on Windows". `looks_damaged` compares the raw first line with `b"1"` and requires a final `\n`.
- Scenario: you hand-edit entryswaps.dat in Notepad (CRLF, or "UTF-8 with BOM") and push it to the copy or game. From then on:
  - every pull of that account fails with "the game file is damaged (its first line is not 1)";
  - every copy from it stops at the pull, and a push from it says "looks damaged";
  - a restore of a backup holding that file is refused;
  - `Session::changed_on_disk` (`session.rs:366`) treats a changed unedited file in that form as "mid-write", so the quiet check never reloads it.
- The editor itself opens and saves the file normally, and a Save rewrites it as LF. The message points the user at the wrong cause.
- Fix: in `looks_damaged`, use the parser's own rules. Trim `\r` and a BOM from the first line, and drop the final-newline test or apply it only to LF files (CRLF files end in `\r\n` anyway). Also use `decode_without_bom_handling` in `SwapFile::parse` (as `prefs.rs` already does), or deliberately strip a BOM, so both sides agree.

**[Minor] Hide-then-unhide a ground item on a fresh account leaves "unsaved edits" that count zero changes** — `crates/osrs-formats/src/prefs.rs:151-160` (`hidden_ground_items_mut` adds an empty kind-3 section), `crates/bankstander/src/ui/ground.rs:41,53`, `crates/bankstander/src/session.rs:235-249` (`prefs_areas` falls back to `[BankTags]`), `session.rs:348` (`changes_by_area`)
- Confirmed with a scratch test: a fresh preferences2.dat (tail `00 00`), push "Bones", remove it. The result is `dirty() == [Preferences2]` and `changes() == 0`, because the file now ends with an empty kind-3 section, so its bytes differ.
- Effects:
  - Save does nothing: `save_then` returns when `changes() == 0`, at `ui/accounts/mod.rs:1095`.
  - Discard is offered (`app.rs:552`).
  - Switching account or copying asks about "unsaved edits" (`dialogs.rs:325`, `mod.rs:1557/1624/1777`).
  - A draft is written every 30 s and offered back at the next start, with nothing visible in it.
- Nothing is lost, but the user is stuck with a phantom unsaved state that only Discard clears.
- Fix: when the hidden list becomes empty and the baseline had no kind-3 section, remove the section. Or have `encode` and `dirty` compare the parsed models, ignoring an empty kind-3 section. Better still, compute `dirty()` and `changes()` from the same rule so they can't disagree.

**[Minor] "Is the game running?" is checked once per operation, not per write** — `crates/osrs-sync/src/ops.rs:95-109` (`ensure_closed`), called at the start of `push_to`, `write_to_game`, `restore_to_game` and `delete_account`
- A long push to several accounts over `su` can take seconds. If you start the game in that window, it can write over files just pushed, or (on the PC client) rewrite them on exit. It can't be closed fully. A cheap mitigation is to check again before each target account in `push_to` and stop with "the game started".

**[Minor] A damaged `synced.txt` is overwritten with only this run's lines** — `crates/osrs-sync/src/synced.rs:90-96` (`read_strict` turns a record that won't parse into an empty one)
- The comment in `record_synced` (`ops.rs:253`) promises a record that can't be read is kept, but one that reads and doesn't parse is replaced. The other files' lines are lost, so the next copy doesn't warn about their conflicts. The impact is low, because a damaged record already means "no warning". Fix: return an error for an unparsable record too, and leave it as it is.

**[Minor] A bank tag with an absurd row value overflows `rows_of`** — `crates/bankstander/src/bank_state.rs:153-155`
- A row near `i32::MAX` in a damaged preferences2.dat makes `max + 2` panic in debug builds and wrap in release. A large but valid row (say 10,000,000) makes a scroll area millions of rows tall. Only damaged files trigger it. Fix: `saturating_add`, and clamp the rows shown.

**[Minor] `write_tags` deletes tag records that the order list doesn't point to** — `crates/osrs-formats/src/tags.rs:405-409`
- Any bank-tag write removes the name, icon and layout records of every slot not in the order list, including slots the game might keep but not show. The game probably never does this, but such data would be lost without a word on the first bank edit. Fix: remove only the slots of tags the user deleted (those read before but not passed in).

**[Minor] The app's own caches are renamed into place without fsync** — `crates/osrs-items/src/lib.rs:162-175`, `crates/osrs-menus/src/lib.rs:369-377`, `crates/osrs-fonts/src/lib.rs:98-125`
- These caches don't use `osrs_sync::write_atomic` (the shared temp-write-and-rename helper), which syncs the file first. After a power cut on the phone they can be empty or torn. All of them can be rebuilt, and `load_index` and `load_cache` fail cleanly, so the only cost is a download. Fix: sync the file before the rename, or share one atomic-write helper.

## 3. Strengths (keep these)

- `Fs` contract: `info` and `is_dir` return `None` or `false` only for "surely missing"; any other failure is an error. This holds everywhere, including the `su` scripts (the `NOT_FOUND` and `NOT_A_DIR` markers, `missing_check`). Without it, a refused `su` could look like "no file" and the save could create one over the real file.
- Atomic writes on both sides. `write_atomic_with` writes the temp file, syncs it and renames it. `write_script` writes the temp file with umask 077 and `set -C`, refuses links, copies the owner and SELinux context before the file is visible, then syncs and moves it. Both clean up after a failure.
- The root shell frames output by length, with a per-session marker, so binary file contents can never be mistaken for a frame. Timeouts and a shell that can't be killed (KernelSU) are handled.
- Backup-before-write in `write_target`, rounds that never collide (`BackupTo::free`), and reuse of a backup with identical bytes. Retention protects backups the current operation made, and `after_keeping` protects the restore source.
- Restore and push read and check every source before writing anything, and refuse as a whole when they can't.
- Edits and jobs:
  - Every job result is checked against the session's revision, so edits made while a job ran are kept (`adopt_saved`, `EditedMeanwhile`).
  - A disk check runs before every save, and the conflict dialog asks about each changed file.
  - After a partial save, the files that were written count as "on disk".
  - The draft keeper's lock order and `floor` logic mean a stale draft is never written after a save.
  - Drafts are written atomically to private storage, and the flush is also called from `onPause` through JNI with `catch_unwind`.
- Format parsers are strict where it matters: sorted record keys, no trailing bytes, text that can't be encoded or contains NUL is refused, and `write_tags` validates everything before changing anything. Cache parsers (js5, menus) check bounds and cap decompression (`MAX_GROUP`).
- Delete refuses any path that isn't exactly an account's folder before it runs `rm -rf`.

## 4. Not checked / couldn't verify

- Whether the real PC client writes entryswaps.dat with CRLF line endings. There is no PC swap fixture. If it does, the CRLF finding above is Critical for PC accounts, so it is worth checking a real file.
- Whether a fresh phone account can have a 0-byte entryswaps.dat. If so, it is locked in the editor (empty header) and called "damaged" by the sync.
- On-device behaviour over `su` (KernelSU and Magisk namespace modes, SELinux `chcon`). I reviewed the script text and the `sh` tests only.
- UI-only modules (text_input, native_bus, Java side), osrs-fonts' TTF builder, and the openrs2 downloader were skimmed for panics only, not reviewed in depth.
- I didn't run the bankstander test suite beyond the one throwaway test.

---

## Review 2 — "Is it safe?" (security, privacy, supply chain)

## 1. Verdict

- **Security:** Good. Every root command is built from fixed text plus single-quoted paths. Every path name that comes from the disk is checked first: account ids must be decimal, and keys and backup names are parsed strictly. Each root call checks for symlinks in the same script, and writes are atomic. I found no injection or path traversal. A fuzz run of every binary parser (2.4M mutated or random inputs) produced no panics. The only residual risks are the documented, accepted symlink race and the trust placed in the shared sync folder.
- **Privacy:** Good. The app sends no telemetry and has no accounts or analytics. It makes three HTTPS-only downloads, with a fixed User-Agent and no personal data: the OSRS Wiki item list, RuneLite item icons and OpenRS2 cache groups. Drafts and the last-opened account are kept in `no_backup`. Text the user types is kept out of logs on purpose. Account ids and keys do appear in logs and Results lines. Backups (which hold account names) sit in the phone's shared storage by design. No real account data is in the repo or in its git history.
- **Supply chain:** Good. `cargo deny check` passes advisories, bans, licences and sources; one advisory is ignored on purpose (chrono unmaintained). `cargo about generate` reproduces THIRD-PARTY-NOTICES.txt byte for byte. No Jagex cache data, RuneScape fonts or secrets are tracked, now or in history. There are 455 crates in the lock (241 ship) and 14 duplicate crate pairs, all harmless.

## 2. Findings

No Critical or Important findings.

- **[Minor] The sync folder is a trust boundary that is checked for format only** — `crates/osrs-sync/src/layout.rs:142` (`/storage/emulated/0/Documents/bankstander`), restore at `crates/osrs-sync/src/restore.rs:44-60`, push via `ops::write_to_game`. On the phone, `current/<key>/*.dat` and `osrs_backups/<key>/*` are in shared storage.
  - **Scenario:** on Android 8–10, which minSdk 26 still supports, any app with the storage permission can read and change these files. On 11+ only an app with all-files access can (a file manager, a sync app). A changed copy or backup that passes `looks_damaged` is written into the game folder as root on the next Push or Restore. Those files also hold each account's name (prefs key 0x0234), bank tag names and ids, and anything with that access can read them.
  - **Impact:** limited to the game's settings. The write is chowned to the game uid with its own SELinux context, so it gives no privilege escalation. This is the price of PC↔phone sync, so the design is accepted.
  - **Fix:** none needed. Optionally, state in README/sync-folder.md that the sync folder holds account names and is readable by apps with storage access. Optionally, keep a hash of the bytes the app last wrote (`synced.txt` already holds hashes) and warn before pushing a copy changed outside the app.
- **[Minor] Account ids and paths go to logcat and the desktop log** — `crates/osrs-sync/src/report.rs:198-233` (every failed Results line is `log::warn!`ed), `retention.rs:209,311,331`, `ops.rs:363-377`.
  - **Scenario:** a bugreport or `adb logcat` shared for support contains `u0-<19-digit id>` keys and full sync and backup paths. Account display names are not logged that I could find. Typed text is deliberately kept out (`fail_private`, and a `native_bus.rs:261` test).
  - **Fix:** fine as is for a single-user tool. If logs are ever shared publicly, log `short_id()` instead of `key()`.
- **[Minor] The panic hook logs the whole panic message** — `crates/bankstander/src/lib.rs:41-46`. A panic whose message is formatted from user data, such as a tag name in an `expect`/index message, would reach the log, which breaks the "never holds typed text" rule in `file_log.rs:4`. I found no such panic site, so this is a hardening note only.
- **[Minor] ureq 2.x is in maintenance mode** — `crates/osrs-items/Cargo.toml:11`, `crates/osrs-js5/Cargo.toml:18` (ureq 2.12.1, rustls 0.23.47, ring 0.17.14, webpki-roots 1.0 through the 0.26 shim). There are no advisories today. The CA roots are fixed at build time, so a very old APK could fail TLS after root rotations. **Fix:** move to ureq 3 when convenient.
- **[Minor] Two JNI crate versions on Android** — `jni` 0.21.1 (ours, `crates/bankstander/Cargo.toml`) and 0.22.4 (from the eframe/winit stack), plus duplicates of jni-sys, windows-sys, hashbrown, syn, thiserror and others (14 in all). Only size and build time are affected. **Fix:** bump to jni 0.22 when next touching `android.rs`.
- **[Minor] .gitignore has no guard for signing material** — `.gitignore`. README step 5 (`README.md:197-203`) correctly keeps `release.keystore` and `release.password` in `%LOCALAPPDATA%`, outside the repo. Nothing stops a copy dropped in the tree from being committed. **Fix:** add `*.keystore`, `*.jks` and `*.password` to `.gitignore`.
- **[Minor, accepted, documented] Symlink and FIFO race inside one root script** — `crates/osrs-sync/src/rootfs.rs:57-61, 94-98`. Exploiting it needs the game's uid to be already compromised and exact timing, and the doc comments state it honestly. Nothing to change.

## 3. Strengths (keep these)

- **Root shell quoting:** `sh_quote` (`rootshell.rs:20`) is used for every interpolated path. Scripts reach the shell quoted whole through `eval` in a subshell (`rootshell.rs:107`). The `nsenter … sh -c` wrapper adds a second, correct quoting level (`rootfs.rs:424-430`). Tests cover `'`, spaces and odd names, and 33 rootfs tests pass.
- **Output framing:** command output is framed by length with a per-session nonce, so file bytes are never searched for markers (`rootshell.rs:131-149`).
- **Path hygiene:**
  - `shell_path` (absolute, UTF-8) runs before every root operation.
  - `plain_abs_path` runs before every `rm`.
  - `is_account_id` (decimal, at most 20 digits) and `AccountId::from_key` filter every name that comes from a listing.
  - `restore::check_set` requires each backup to sit directly in its own account's folder with a parsed name.
  - Leftover temporary files are removed only when the name parses exactly.
- **Symlink refusal everywhere:** the `no_symlinks` guard runs in the same root call as the command. `LocalFs` checks `symlink_metadata` before every read and write, and `remove_file` removes plain files only.
- **Untrusted input limits:**
  - Containers are capped at 16 MiB, and the declared decompressed length is enforced (bomb test).
  - Icons are size-checked from the PNG header before decoding, and only bytes that decode are cached.
  - Bodies are capped (1 MiB per icon, 64 MiB on OpenRS2).
  - Requests are HTTPS-only (tested), with read and whole-request deadlines.
- **`unsafe`:** five blocks, all at the JNI or startup boundary, each with a correct SAFETY note. The dex buffer is leaked deliberately, `flush_draft` catches unwinds, and every JNI call runs in its own local frame.
- **Privacy design:** drafts and `last_account.txt` live in `no_backup`. Typed text is kept out of logs. Test fixtures are scrubbed ("Test Main" and "Test Alt", ids 5555…/1222…), and git history matches.
- **Licences:** the notices are generated, current, and shown in the app. The Pixelify OFL text is bundled. RuneScape fonts and cache data are built at run time on the user's device and never committed.

## 4. Not checked / couldn't verify

- I did not run the 6 ignored rootfs tests, which need a Unix `sh` or dash, and did not test on a real rooted phone (Magisk or KernelSU behaviour, SELinux contexts).
- No `cargo audit`, because it is not installed. `cargo deny` used its locally cached advisory DB; I did not confirm when that DB was last updated.
- I did not review AndroidUi.java line by line beyond its intents, file and font loading and `BitmapFactory`, which only reads icons the app cached itself after a size check.
- The fuzz run covered prefs, swaps, tags, item/npc/object defs, sprites/metrics, the reftable, containers and `split_group`. It did not cover `native_bus::decode`, `synced::parse`, the retention and removed-accounts parsers, or the draft file format, which I only read.
- I did not inspect the generated APK manifest; `allowBackup` and `debuggable` were inferred from cargo-apk defaults.

---

## Review 3: Is it efficient?

## 1. Verdict

- Performance: good. Per-frame work is mostly guarded (dirty() cached per revision, item search cached per query, lists virtualised, bank grid draws only visible rows). Remaining per-frame costs are small allocations, not algorithmic problems.
- Resource use / battery: good. No continuous repaint loop at idle; repaints are requested with delays and only while something is pending. Only unbounded growth is the backup folder under the default "keep forever" and the in-memory icon texture map (both small in practice).
- Scalability / su cost: good. One long-lived root shell per job batch, constant-call listings (there is a test for it). The real exposure is backups growth and status refresh cost that grows linearly with accounts x backups.
- Cost: nothing notable. Release profile is thin LTO, 1 codegen unit; `image` is png-only. (I did not measure APK size or build time.)

No Critical or Important efficiency findings. Real file sizes are tiny (prefs2 about 6 KB, swaps about 7 KB in the fixtures), so clones and re-encodes per edit are cheap.

## 2. Findings (most severe first)

[Minor] Backups grow without bound by default — crates/osrs-sync/src/retention.rs:29-33 (`Keep::Forever` is the default), :83-106 — Every save/pull/push backs up each file it writes. With no setting file, nothing is ever pruned, so a phone that saves daily accumulates hundreds of small files per account (each about 6-7 KB, so tens of MB per year; storage is fine, but the file count drives listing cost, see next finding). — Fix: consider defaulting to `Last(DEFAULT_LAST)` on first run, or show the backup count/size in the Settings screen so the user notices.

[Minor] Account refresh cost is O(accounts x (files + backups)) through su — crates/bankstander/src/ui/accounts/mod.rs:1383-1396, crates/osrs-sync/src/backup.rs:240-259, crates/osrs-sync/src/accounts.rs:142-158 — Each "Reading accounts" job does per account: 3 stat calls (discover) + 3 stat calls (status_for, the same paths again) + one directory listing of the whole backup folder (list_backups, only to get the newest time, `.first()`) + one full read of preferences2.dat for the name. With 10 accounts that is about 80 shell round trips; with several hundred backups each, the listing output grows. Still fast on the persistent root shell, but it runs at start-up, after Refresh and after the sync-folder choice. `list_backups` groups with a linear `find` per file (O(n^2) in backups; 1000 backups = about 3M comparisons, fine; 50k would not be). — Fix (only if it ever shows): reuse the `discover` stat results for `status_for`; get the newest backup time from the name list only (names carry the timestamp) instead of building full sets; use a BTreeMap for grouping.

[Minor] Draft snapshot clones the whole Workspace, undo stack included, on every edit — crates/bankstander/src/drafts.rs:468-472 (`ws.clone()` when the revision changes), session.rs:166, 496 — Each edit while dirty clones the session including up to 50 undo steps (each a full model clone) and keeps that copy in `pending`, so memory is roughly 2x and the clone is repeated per edit on the UI thread. At current file sizes (a few KB per model) this is well under a millisecond and under 1 MB; it would matter only with a very large swaps file (thousands of lines x 50 steps). The same clone happens in `check_disk_for` (accounts/mod.rs:1015) when the app regains focus. — Fix: clone a slimmed session (without undo/redo) for the draft/disk-check, or snapshot only `encode()` output.

[Minor] Per-edit triple clone of the model — crates/bankstander/src/ui/bank/mod.rs:394-429, ui/swaps.rs:217-228, ui/ground.rs:229-246 — an edit clones the model for `trial`, again for the undo step, again when assigning (`*m = trial.clone()` in the bank), then re-encodes for dirty(). Per edit, not per frame, so harmless at these sizes. No action needed unless files grow 100x.

[Minor] Icon textures are never evicted — crates/bankstander/src/icons.rs:102, 233, 314 — `textures: HashMap<i32, TextureHandle>` only grows. Each icon is about 36x32x4 = 4.6 KB of GPU/CPU memory. Practical bound is the number of distinct items the user has displayed (a few hundred = about 1-2 MB). Worst case if someone scrolls the whole picker/bank: thousands = tens of MB. The on-disk icon cache (`item-icons/`) also never shrinks (about 1-2 KB each). — Fix: cap the map (e.g. 512 entries, drop least recently used); the Java add dialog already scopes its bitmap map to the dialog.

[Minor] Small per-frame allocations in hot loops — crates/bankstander/src/ui/bank/grid.rs:173-203 (`items.label(id)` allocates a String per visible item per frame, plus `format!("Item {}")`), herb_labels.rs:202-210 (`label()` classify + two `to_owned()` + two galleys per visible item per frame), swaps_state.rs:388-395 (`visible()` lowercases every line name each frame when a filter is set; `OptionsKind::of_line` per line when a category is set), ground.rs:132-134 (lowercases every hidden name each frame the screen is drawn), grid.rs:`placements(&tag.items)` each frame — All bounded by visible rows or list length (a few hundred to a few thousand short strings) and egui only runs a frame on input, so this costs well under a millisecond on realistic data. The author already ships a 2000-line frame benchmark (`bench_swaps_frame_2000_lines`, ui/swaps.rs:1754) and virtualised lists. — Fix if ever needed: memoise by (revision, filter, category) the way `ItemSearch` does for item search.

[Minor] Search worst case scans the full item list — crates/osrs-items/src/lib.rs:116-131 — `search` is O(N) over about 30k pre-lowercased names with no allocation per item; prefix matches stop early at `limit`, but a query with few or no matches scans everything. It is cached per (query, db.len()) (ui/picker.rs:104-112, swaps add dialog ui/swaps.rs:960) and only re-run when the text changes, so about one scan per keystroke. Fine.

[Minor] Keyboard-open polling on Android — crates/bankstander/src/text_input.rs:463-511 — while a native text field is open the app repaints and polls JNI at 100 ms (while typing) then 250 ms (idle > 2 s). That is deliberate and bounded (about 4 frames/s idle, only while a field is open). Failed toasts do not repaint (session_bar.rs:280-287 only counts Ok toasts). The job spinner repaints continuously only while a job runs.

## 3. Strengths (do not change)

- `Session::dirty()` / `changes()` are computed once per revision via `OnceLock` (session.rs:629-650); every mutation goes through `*_mut` which bumps the revision. Not recomputed per frame.
- Item search: names pre-lowercased and sorted once at load; no allocation per item per query; result cached by query (picker.rs, swaps add dialog).
- Virtualised lists: swaps `dense_rows`/chips only build rows in view, ground uses `show_rows`, bank grid only draws visible rows (`is_rect_visible`, `grid.visible_rows()`).
- Icons: 4 worker threads, queue with "wanted this frame" staleness so scrolled-past icons are dropped before download (icons.rs:23, `STALE_FRAMES`); failures retried only after 30 s; "no icon" remembered 7 days on disk; PNG size capped at 64 px before decoding (icons.rs:395-401). Items-seen texture decode happens off the UI thread.
- Idle battery: repaints are `request_repaint_after*` with computed delays (toast fade, draft timer, long-press), insets re-read about once a second only when a frame happens anyway, no timers or Handler loops in the Java layer.
- Drafts: written off the UI thread, at most every 30 s while edits are new, only when the revision changed (drafts.rs:458-505); atomic writes.
- su: one long-lived root shell per job (rootshell.rs header comment), framed output, constant-root-call listing test (`list_backups_makes_constant_root_calls`), name lookup reads at most 5 backups (`read_names_reads_at_most_5_backups`).
- Toasts capped at 3 (`MOST`); undo capped at 50 (`UNDO_STEPS`); egui `data` temp keys are fixed ids, not per-row (only a test-only per-row key in ground.rs).
- Retention prune after each operation lists only the touched accounts, and never below 5 backups per kind.

## 4. Not checked / couldn't verify

- Benchmarks run (release, desktop, not a phone): swaps view with 2000 lines = 4.24 ms/frame; name suggestions with 2000 lines and 16265 items, query "a" = 0.21 ms. A phone is slower (perhaps 3-5x), but frames only run on input. The rest is from reading the code.
- APK size and compile time: not measured.
- Real su latency per call on a device, and actual sizes of a long-used account's preferences2.dat (with many layouts/tags): not available; estimates use the 6-7 KB fixtures.
- Memory of `ItemDb` (name stored in items, by_name, by_folded, search_names: about 4 copies of about 30k names, an estimated 4-6 MB) not measured.
- Java side checked only for timers/loops/bitmap caches, not for layout cost of the add dialog's result rows.

---

## Review 4: Can humans live with it?

## Verdicts
- Readability: comments are good (they explain why), naming is clear. But a few files are too big to hold in your head. `ui/accounts/mod.rs` is about 2800 production lines, one struct with about 40 fields, 138 methods, and a 318-line `poll_job`.
- Maintainability: reasonable tests and clear module docs. The main risks are the "several flags that must move together" patterns in `AccountsScreen` and the duplicated selection state in swaps.
- Simplicity: little dead code. The `cfg_attr(allow(dead_code))` platform gating is consistent and justified. Test-only hooks in production types are a mild smell.
- Consistency: mostly good. Errors are a mix of typed errors in osrs-sync and `Result<_, String>` in the editor.
- Documentation: code comments are good, but README.md and sync-folder.md are materially stale against the current UX (an Accounts home with live-first editing, not a Sync screen).

## Findings

[Important] README.md and sync-folder.md describe the retired "Sync screen" and its old vocabulary — README.md:67, 74-78, 88-110, 151-155, 268; sync-folder.md:5, 40, 41 — The README says "starts on the Sync screen", describes Pull / Push / Pull PC / Push PC / "Open folder…" / Edit / "Remove…" and "Sync screen actions". The app now starts on the Accounts home. `app_wording_tests.rs:10` and `app_accounts_home_tests.rs:148` assert that "Pull", "Push", "Sync screen" and "current/" no longer appear in the UI. Nothing in README.md mentions undo, live-first editing (edits go to the game's own files and Save backs them up), the adaptive Compact/Medium/Expanded layout, the bottom nav or toasts. A reader (or you in six months) following the README will look for buttons that do not exist, and will not learn how Save, drafts and backups relate to the live files. Fix: rewrite the "Sync screen" sections as "Accounts screen" (Open, Copy settings, Backups…, Remove from list, Delete…, Save, Discard), add a short "Editing model" section (live edit, backup before save, draft every 30 s, undo/redo, toasts), and fix sync-folder.md lines 5, 40 and 41. Also fix the "Sync screen" wording in code comments: `osrs-sync/src/accounts.rs:78`, `removed.rs:8`, `rootfs.rs:400`, `rootfs.rs:1676`, `build.rs:67`. `build.rs:67` and the README's Licences paragraph (line 268, "foot of the Sync screen") are user-visible.

[Important] `AccountsScreen::poll_job` is a 318-line match over `Job` that also mutates about 15 fields — `crates/bankstander/src/ui/accounts/mod.rs:1896-2214` — Each arm (Status, Ran, Copied, Deleted, ...) repeats the pattern `apply_reread`, then a toast, then `self.log.insert(0, run)`, then `show_result`. The Status arm assigns 10 fields by hand from a 13-field enum variant (line 1910), so adding a status field means editing the enum, the producer and this arm, and forgetting one compiles fine. Fix: make `Job::Status` carry a `StatusData` struct and have an `apply_status(&mut self, data)` method, and give each arm its own method (`on_ran`, `on_copied`, `on_deleted`) so that `poll_job` is a dispatcher of about 30 lines.

[Important] The accounts module is a god object — `ui/accounts/mod.rs:613-690` (struct `AccountsScreen`) — It holds about 40 fields, several of them clusters that must be kept in sync by hand:
  - `closed_by_remove`, `reopen_when_back` and `open_after_read` are three `Option<(AccountId, SaveTarget, Layout)>` fields that are one state machine ("undo of Remove: close, wait for the account to come back, reopen").
  - `reopen_due`, `reopen_note` and `last_account` form the start-up reopen.
  - `job` and `quiet` are two job receivers.
  - `disk_check_due` and `toast_due` are deferred actions.
  - `keep`, `keep_edit` and `retention_ask` form the retention UI.
  A stranger cannot tell which combinations are legal, for example whether `open_after_read` set while `closed_by_remove` is also set is possible. Fix: group the clusters into small structs or enums (for example `enum RemoveUndo { Idle, Closed(..), Waiting(..), Reopen(..) }`, a `StartReopen` struct, a `Retention` struct) and move them to submodules next to `dialogs.rs` and `report.rs`.

[Minor] Duplicated selection state in the swaps view — `ui/swaps.rs:243-251, 396-422` — `selected` (a line index) is mirrored by `selected_line` (a clone of the line) and `selected_of` (the line count), so the selection can follow the line across undo and reload. This works, and the comment explains it, but it needs `settle()` and `keep_selected()` called every frame in the right order. If a new code path edits `f.lines` and skips `keep_selected`, the selection silently jumps to a different line. Fix: store a stable line identity instead of an index (or one `Selection { index, line, of }` struct with a single `follow()` method), and note in the doc that the order is `settle` then `keep_selected`. `ui/bank/mod.rs:231` has its own `selected: Option<usize>` with the same index-drift risk (not checked in depth).

[Minor] Test-only hooks live inside production types — `ui/accounts/mod.rs:49-96` (`FsMaker.shared`, `layout_override`, `picked_for_test`), `app.rs:919`, `session.rs:527/578`, `bank_state.rs:146`, `swaps_state.rs:20` (a `KEYS_MADE` thread-local counter inside the production `name_key` at `swaps_state.rs:20-21`), `dialogs.rs:187-208` — Each `#[cfg(test)]` field or branch means production code has a second path that tests take, so tests do not exercise the real `FsMaker::make()` branch on desktop. This is the standard price of the in-memory harness and is acceptable, but the `KEYS_MADE` counter inside a hot-path function is the one I would move: count through a test-only wrapper instead. Keep the rest.

[Minor] Hard-coded layout numbers repeated across files — `ui/swaps.rs:749, 1104, 1149`, `ui/bank/grid.rs:93, 141, 234, 288`, `ui/bank/mod.rs:134, 482, 488` (`320.0`, `220.0`, `24.0`, `340.0`, `360.0..480.0`, `0.45`, `100.0`, `200.0`, `36.0`) — They sit beside `theme::SPACE_*` and `layout::TOP_SLOT_W` constants, so the codebase has two styles. The bank side panel width is 340.0 in one place and `inspector_width` clamps 360..480 in another, so the two bank layouts can drift apart. Fix: move them into named constants in `ui/layout.rs` or `ui/theme.rs`.

[Minor] Stringly-typed errors in the editor — about 32 `Result<_, String>` / `map_err(|e| e.to_string())` sites in `bankstander/src` and `osrs-sync/src` (for example `app.rs` `load_item_db`) — osrs-sync has typed outcomes (`Refused`, `End`, `Report`); the editor then flattens other failures to `String`, so callers cannot tell "offline" from "corrupt cache" without parsing text. Not harmful at the current size. Fix when touching: a small `enum` per job in the editor.

[Minor] Very large files with a lot of inline tests — `ui/widgets.rs` (2337 lines, with the tests from line 1768), `ui/swaps.rs` (1781; tests from line 1580), `ui/accounts/mod.rs` (tests from 2849), plus 13 `app_*_tests.rs` files of 400 to 2400 lines — `widgets.rs` is a grab-bag (menus, dialogs, chips, drag gestures, bottom nav, option rows, slots); a reader must scroll through 2000 lines to find the one widget. Fix: split into `widgets/{dialog,menu,chip,drag,nav,slot}.rs` with a re-exporting `widgets/mod.rs`. `app.rs` `layout()` (117 lines) mixes the compact and wide branches; extract `layout_compact` and `layout_wide`.

[Minor] Docs process drift — `docs/todo.md:3` — The todo file's "Active plan" is still the 2026-12-14 review fixes, while the latest work is the 2026-12-15 UX overhaul (the spec exists, and the rulings are in `docs/superpowers/rulings/`). `docs/todo.md:44` lists R10 "Clean the git history" as open. Fix: point the todo at the UX overhaul plan and mark or drop R10.

[Minor] `README.md:77-78` says the UI-test screenshots are written to `.superpowers/sdd/2026-12-02-bankstander/task-10b-*.png`, a path from an old task. Also `README.md` line "There is no CI (the repo has no remote)" depends on a fact that may have changed; check before leaving it in.

## Strengths
- Doc comments consistently explain why and what the invariant is (for example the `*_mut` accessors in `session.rs` saying "call only when editing, never every frame"; the sort stability rationale in `swaps_state.rs`).
- Platform gating via `cfg_attr(..., allow(dead_code))` is narrow and consistent, and there is no stray `#[allow]` or TODO/FIXME.
- osrs-sync has a clean public surface: private modules plus a curated `pub use`, with `MemFs` behind a `testing` feature.
- `ops.rs` is only about 320 production lines (the rest is tests), so the "giant file" is a test-size issue, not a design one.
- Job and toast wiring is uniform: `spawn` plus `Running` guard plus `Toast`/`ToastAction`.
- Strong headless UI test coverage that guards wording and layout.

## Not checked
- `AndroidUi.java` (1312 lines) and `bankstander-android`, `osrs-js5/menus/fonts/items` readability.
- Full audit of unused `pub` items (no tool run; the `pub fn` count in bankstander is about 400, many of them `pub` inside private modules).
- Whether `docs/lessons.md` is up to date with the latest corrections (it exists, 139 lines).
- Did not run clippy or the tests.

---

## Review 5: Is it well structured?

Scope: architecture and layering, API design and on-disk compatibility, modularity and reuse.
I read the code and ran nothing. Line numbers are from the current branch head (5a81ed8).

## 1. Verdicts

**Architecture and design.** The crate layering is clean and goes one way. osrs-formats depends on nothing of the app, osrs-sync depends only on osrs-formats, and no lower crate knows about egui. In the editor, the model modules (`session`, `drafts`, `swaps_state`, `bank_state`, `menus`) are egui-free, and the views never touch `Fs` or parse bytes. There is one real structural problem: `AccountsScreen` (ui/accounts/mod.rs, about 2,950 production lines) is a UI type, but it also holds the app's job runner and the whole session lifecycle (open, save, save-then, re-read, disk check and conflicts, drafts at start-up), plus the Results log, retention and folders for Settings. `App` itself is acceptable.

**API design and compatibility.** The crate contracts are explicit and well documented: `Fs` with strict and lenient reads, `Refused` vs `Report`, `SaveTarget`, and structured `Subject` lines. One contract is split: "no root" comes back in two forms. The files the app writes are mostly versioned or tolerant:
- backups: UTC `Z` names, and old local-time names still read
- `menus.json`: has a `format` field
- `items.json`: an old cache loads
- retention: an unreadable setting falls back to Forever, the safe direction

The weak points are small and don't lose data. Drafts and the herb-label settings are strictly parsed and have no forward-compatible extension point. `removed-accounts.txt` drops lines it doesn't understand when rewritten, and it is shared across devices that may run different versions.

**Modularity and reuse.** Reuse between the bank swaps panel and the Swaps screen is already right: both use `LineEditor`, `Edit` and `apply_edit`. The duplication worth removing is the edit-commit protocol, copied at three write sites. `widgets.rs` (about 1,770 production lines) is a coherent widget kit that has outgrown one file. `add_dialog` keeps its own sprite cache beside `Icons`. Nothing calls for a new abstraction layer.

## 2. Findings (most severe first)

**[Important] Model edits stay correct only because every caller follows a doc comment. A missed revision bump would let a save overwrite edits.**
- Where: session.rs:494-616 (`push_undo`, `*_mut` calls `mark_changed`, `note_edit`, `pub original`). The protocol is repeated in ui/swaps.rs:214-232, ui/bank/mod.rs:419-431 and ui/ground.rs:229-250. `original` is also written from ui/accounts/mod.rs:1989.
- What each site does: clone the model as a trial, apply the change, compare with the current model, `push_undo(kind, area, snack)`, overwrite through `*_mut()` (which bumps the revision), then `note_edit(area)`.
- What rests on it: the revision is what jobs use to tell whether the session was edited while they ran. `Job::Saved`, `Opened`, `Restored` and `DiskChecked` all compare revisions before replacing the session (ui/accounts/mod.rs:1994, 2042, 2089).
- Failure scenario: a fourth edit site is added (say, bank layouts or a new prefs area). It writes through a path that doesn't bump, or forgets `push_undo` or `note_edit`. A save started before that edit then sees an unchanged revision and replaces the session with the re-read files, so the edit is gone. Or Undo skips the edit, or the change count is wrong. Today all three sites get it right, but only by convention: the comment at session.rs:583 says "only when actually editing, never every frame".
- Fix: add one entry point to `Session`, for example `fn commit<M>(&mut self, area: Area, snack: Option<String>, edit: impl FnOnce(&mut M) -> Result<(), E>) -> Result<bool, E>`, or per-file `commit_swaps(alt, trial, …)` and `commit_prefs(area, trial, …)`. It would do the trial, compare, undo step, replace, bump and count in one place. Then make `swaps_mut`, `swaps_alt_mut`, `prefs_mut` and `push_undo` private, plus a test-only escape for drafts.rs:744. Replace the `pub original` write with `Session::note_written(kind, bytes)`.
- Payoff: the three call sites shrink to one line each, and the invariant that guards against losing edits is enforced by the compiler.

**[Important] `AccountsScreen` is the app's controller wearing a screen's name.**
- Where: ui/accounts/mod.rs:613-697 (38 fields), `Job` with 18 variants at :392-479, `poll_job` at :1896-2214 (about 320 lines in one `match`), 26 `*_for_test` hooks at :2850-2990.
- What it holds besides drawing the account cards:
  - the background job runner (`start`, `spawn_job`, the `RUNNING` static that lib.rs:98 reaches into)
  - save, open, reload, conflict resolution and "Save first" chains (`Then`, `Check`)
  - the draft question at start-up
  - the Results log, Keep backups and the folders sections that Settings draws (settings.rs:56-65 calls `accounts.retention_section`, `log_section`, `folders_section`, `error_line`, `refresh_fonts`)
- `App` passes `&mut Option<Workspace>` into it for nearly every call. It also imports `crate::app::spawn`, so app and accounts import each other.
- Failure scenario: any change to the save path (a new file kind, a new "Save first" follow-up) means editing a 3,000-line UI file whose one `match` touches the toasts, the log, drafts, the open session and screen switching. The bank and ground screens depend on this save logic but can only reach it through the Accounts screen. That makes regressions in unrelated flows likely, and it already forces 26 test hooks onto the production type.
- Fix, incremental and in order:
  1. Move `Job`, `Run`, `Then`, `Check`, `Reread`, `OpenAtStart`, `spawn`/`start`/`set_job`, `poll_job`/`poll_quiet`/`disk_checked`/`replace*` and the save, open and restore starters into an egui-free `jobs.rs` (or `controller.rs`) type that `App` owns. It needs `egui::Context` only for `request_repaint`, and it returns the existing `Outcome`.
  2. Give Settings its own small state (log, keep, keep_edit, retention_ask, sync_dir) that reads from that controller, not from `AccountsScreen`.
  3. Leave `AccountsScreen` with the cards, the ⋯ menus and its dialogs. It would send `Action`s to the controller.
- Payoff: the save and open state machine can be tested without a UI. Settings stops depending on Accounts. The biggest file in the app roughly halves.
- Keep these as they are: `Outcome` as the way results flow up to `App`, and the `Job` enum itself.

**[Minor] The swap edit commands live in a UI module that another screen imports.**
- Where: ui/swaps.rs:32-96 (`Edit`, `OptEdit`) and :214 (`apply_edit`), imported by ui/bank/side.rs:16.
- Problem: `ui::bank` depends on `ui::swaps` for the domain mutation. ui/swaps.rs (about 1,580 production lines) also mixes the screen with two reusable components.
- Fix: move `Edit`, `OptEdit` and `apply_edit` into `swaps_state.rs`, which becomes a thin call to the new `Session::commit`. Split ui/swaps.rs into `ui/swaps/{mod.rs (SwapsView), new_swap.rs, line_editor.rs (LineEditor, OptionList)}`.
- Payoff: clearer ownership. This is mechanical work.

**[Minor] `widgets.rs` is one 1,770-line file with five separate clusters.**
- Where: ui/widgets.rs:92-147 safe-area and chrome context state; :177-296 item slots and row icons; :486-765 buttons, chips and checkbox; :1056-1350 dialogs and modals; :1353-1690 menus, hold and drag gestures.
- Fix: turn it into `ui/widgets/` with those submodules and `pub use` them from `mod.rs`, so no call site changes. Don't merge or abstract further: each function already has callers and the names are consistent.
- Payoff: navigation, and the gesture code (the riskiest part) can be reviewed on its own.

**[Minor] `App` holds the loading state of two subsystems in loose fields.**
- Where: app.rs:181-210. Menus take 7 fields (`menus`, `menus_load`, `menus_available`, `menus_rx`, `menus_forced`, `menus_unchecked`, `menus_source`); the item list takes 3 (`db`, `db_rx`, `db_error`). Their polling is at app.rs:101-148 and 223-234, and app.rs:743-755 builds the Settings text for them inline.
- Fix: a `MenusState` with `load`, `refresh`, `poll`, `busy` and `info() -> MenusInfo`, and an `ItemsState` to match, in menus.rs and a small items module.
- Payoff: `App` reads as wiring only. Low risk.

**[Minor] "No root" has two forms in the osrs-sync API.**
- Where: osrs-sync/src/report.rs:248-256 documents that `Err(Refused::NoRoot)` comes from save, restore, delete and copy_conflicts, while an `Ok` report with a `NO_ROOT` failure line comes from pull, push and retention. "A caller that needs to know must check both."
- The editor already special-cases it: ui/accounts/mod.rs:2167 treats `Err(NoRoot)` as "nothing changed", and :2773 builds a `NO_ROOT` line by hand.
- Failure scenario: a new caller checks only one form and treats a no-root run as a success or as an empty result.
- Fix: settle on one form the next time these functions change. For example, every op returns `Err(Refused::NoRoot)`, and the UI turns that into a titled failed run in one place (`refuse`). Until then, keep the doc comment.

**[Minor] The draft and herb-label files can't be extended compatibly.**
- Drafts: `Draft::parse` rejects any unknown key (drafts.rs:251, "a line is unknown"), and the magic line carries a version (drafts.rs:33).
- Herb labels: `herb_labels::parse` returns `None` on any unknown key or unless exactly 4 keys are present (herb_labels.rs:179-183).
- Failure scenario: a later version adds an optional draft key or a fifth display switch. If the user then runs an older build (the desktop exe from another folder, or an APK reinstall), it ignores the drafts entirely, which aren't deleted but aren't offered either. The display settings silently go back to the defaults, and the next change overwrites the newer file.
- Fix: ignore unknown keys in both. Keep the magic or version line for changes that are truly incompatible. For drafts, list the optional keys in one place.

**[Minor] `removed-accounts.txt` drops unknown lines when rewritten.** This is documented at removed.rs:5-6, and the file is shared between the phone and the PC.
- Failure scenario: one device runs a newer version that has written a key an older version can't parse (a new `Place`). Removing or bringing back an account on the older device silently un-removes that entry.
- Fix: keep the lines that don't parse as raw text on rewrite. It is a few lines in `set_removed`.

**[Minor] The add dialog keeps a second texture cache that reads PNGs on the UI thread.**
- Where: add_dialog.rs:29 and :337-346. The cache is keyed by path, filled with `std::fs::read` and decode, and kept per dialog and in `BankView::find_sprites` (ui/bank/mod.rs:242). It runs alongside `Icons` (icons.rs:207-231), which already caches item textures.
- Cost: the same item can be uploaded twice. A fresh search reads up to 50 files on the frame that shows it (bank side.rs:135, ground.rs:212). The files are small, so this is mainly duplication.
- Fix: `AddRow` carries the item id, so draw with `Icons::texture(id)` and drop `Sprites`. `result_row` would take `&mut Icons`. Note that the native Android dialog still needs the file path.

**[Minor] Four separate "write temp then rename" helpers.**
- Where: `osrs_sync::write_atomic` (fs.rs:219, with fsync and a folder sync) and three local copies: osrs-items lib.rs:163, osrs-menus lib.rs:370 and osrs-fonts lib.rs:102 (no fsync, fixed `.tmp` names).
- All three local copies write caches that can be rebuilt, so this is low risk.
- If touched: don't make the leaf crates depend on osrs-sync just for this. Either leave them or have each crate take a writer callback. Not worth a new crate.

**[Minor] Module placement in bankstander.**
- UI modules sit at the crate root next to the models: `add_dialog.rs`, `text_input.rs`, `icons.rs` and the drawing half of `herb_labels.rs`.
- 13 `app_*_tests.rs` files (about 15k lines) sit in `src/` and are mounted through `#[path]` chains from app.rs:1034 and app_ui_tests.rs:921-1198.
- Fix, optional and mechanical: move them under `ui/` and `src/tests/`. Low payoff, so do it only alongside the `AccountsScreen` split.

## Ranked refactor plan (payoff per effort)

1. **`Session::commit` and private `*_mut`** (first Important finding). About half a day. This has the highest payoff: it guards against lost edits and simplifies three views. Do it first.
2. **Move the job runner and session lifecycle out of `AccountsScreen`** (second Important finding), in three steps. A few days. This removes the main maintainability risk. Move the code without changing behaviour, and keep the existing app tests as the safety net.
3. **Move `Edit` and `apply_edit` to `swaps_state` and split ui/swaps.rs.** About an hour once step 1 is done.
4. **`MenusState` and `ItemsState` out of `App`.** About an hour.
5. **Make drafts, herb labels and the removed list tolerant of unknown lines.** Each is small. Do them before the next format change, not after.
6. **Split `widgets.rs` into submodules; drop the `add_dialog::Sprites` cache.** Mechanical; do whenever convenient.

## What NOT to change

- **The crate split and its direction** (formats ← sync ← editor; js5 ← menus and fonts; items standalone). It is right, and osrs-sync has no UI dependency.
- **The `Fs` trait as it is**, including the game-process methods (`game_running`, `stop_game`, root). Splitting it into an "Fs" and a "Platform" trait would double the fakes for little gain. `MemFs` covering everything is what makes the 2,500 lines of ops tests possible.
- **`Report`/`Subject` carrying user-facing text.** Structured `Subject` lines plus a label callback (`Subject::text`) are already enough for a one-language app. A localisation or presenter layer would be the wrong abstraction.
- **`Session` in the editor rather than in osrs-sync.** It owns undo, counts and the parsed models, and it is egui-free. Undo belongs there.
- **`drafts::Keeper`'s design:** a snapshot offered every frame, written off-thread, one file per source, and unreadable drafts ignored but never deleted.
- **The backup naming scheme** (UTC `Z` names, old names still read, only parsed names ever pruned). An older version can never delete a newer version's backups.
- **The bank swaps panel reusing `LineEditor` and `apply_edit`.** Don't try to merge its "+ New bank swap" flow with the Swaps screen's `NewSwap`: the rules differ (one line per bank kind), so the two flows are not the same abstraction.
- **`Outcome` as a flat struct of what changed**, rather than callbacks or an event bus.
- **`menus.json` and `items.json`'s format handling.**

## 3. Strengths

- Clean dependency direction. No format parsing or file access in the views; they go through `Session` and parsed models.
- The `Fs` abstraction has precise strict and lenient semantics. `MemFs` makes the sync layer and the UI flows testable end to end.
- Session revisions guard against lost edits across async jobs. They are checked consistently at every place a job could replace the session.
- On-disk compatibility has been handled deliberately: legacy draft locations and the legacy single file are still read, old backup names still read, and old item caches load. Retention reads strictly but falls back to keeping everything.
- Shared editing components (`LineEditor`, `OptionList`, `AddDialog`, `Items` and `Picker`) are reused rather than copied.

## 4. Not checked / couldn't verify

- I didn't review the Java side (AndroidUi.java, 1,312 lines) or the `native_bus` line protocol beyond the module headers.
- I didn't build anything or run tests. The findings come from reading the code.
- I didn't trace rootfs.rs or rootshell.rs internals; that is outside the structure concern.
- I didn't check eframe's own storage format (`sync_dir`, `last_account`) across eframe upgrades.

---

## 6 - Verify and run it (testability, observability, deployability, portability)

## 1. Verdicts

- Testability: strong. `cargo test --workspace` passed on the first try: 704 bankstander + 221 osrs-sync + 40 formats + 19 menus + 18 items + 10 js5 + 9 fonts = 1021 tests, 0 failures, about 45 s wall clock including build (editor 28 s, sync 2.5 s). Two further runs of `-p bankstander` gave 0 failures (705 passed; the one-test difference is probably feature unification, not flakiness). The 6 ignored osrs-sync `sh_*` tests (real POSIX shell) all pass, but take 184 s. The gaps are the Android-only layers and the real-filesystem edge cases below.
- Observability: adequate. Logcat tag `bankstander` on the phone (Info+), a panic hook that logs with location, `log.txt` with 1 MB rotation on desktop. Nothing the user can see on the phone without adb.
- Deployability: works for a single-developer sideload flow, but there is no CI and no automated release or checksum step. The keystore is handled sensibly (outside the repo, password in a file, env vars).
- Portability: effectively Windows + Android arm64 (API 26+). Linux/macOS desktop would build but silently use `/tmp`. Time handling is consistent (UTC in names, local for display).

## 2. Findings

[Important] No CI at all - repo root has no `.github/` or other pipeline - 1021 tests, `cargo deny`, clippy and fmt only run if the developer remembers (README lines 66-76 list them as manual steps). The Android build is not run by anyone except by hand, and `cargo apk check` is "after touching Android-only code" by convention. A regression in `android.rs` or `AndroidUi.java` (never compiled by `cargo test`) ships unnoticed until the APK build. Fix: one workflow running `cargo test --workspace`, `cargo clippy`, `cargo deny check`, and `cargo check --target aarch64-linux-android -p bankstander` on push.

[Important] Android-only code is untested by any automated check - `crates/bankstander/src/android.rs`, `java/dev/bankstander/app/AndroidUi.java`, `crates/bankstander-android` (README line 258 admits it). The JNI bridge (`android.rs:44,102-113`, `set_add_rows` at 279), the Java dialog, window insets and permission paths have zero tests; `cargo test` compiles none of it (the `android` cfg is off). The only runtime evidence is `RootFs` through a fake `su` shell script (rootshell tests, strong). Failure scenario: a JNI signature typo or a Java edit passes all 1021 tests and crashes on the phone at the add dialog. Fix: at least compile-check the target in CI; keep a short manual device smoke checklist in the README.

[Important] Real-filesystem atomic write has thin direct coverage of the failure paths - `crates/osrs-sync/src/fs.rs:219-258` (`write_atomic`, `write_atomic_with`). Tests exist for "makes the folder and leaves no temp" (fs.rs:832) and the symlink refusal, but nothing simulates a failed rename or a rename over a read-only/locked destination on Windows (antivirus or a sync tool holding the file, a common real case), nor a crash between `sync_all` and `rename`. The game files themselves are written through `RootFs` scripts on the phone (covered by `sh_*` tests) and `LocalFs` on desktop; the Windows rename-over-existing semantics are only exercised on the developer's own PC. Fix: add a test with a read-only destination and a held-open file on Windows (`#[cfg(windows)]`) asserting the old file is intact and the temp is removed.

[Important] Real wall-clock sleeps in tests make them slower and timing-sensitive - `crates/bankstander/src/app_session_bar_tests.rs:273` and `:462` (`thread::sleep(1100 ms)`) so two saves get distinct one-second backup names (`backup.rs:18-24` names to the second, `_N` suffix only on collision within an operation). They passed in all three runs. Risk: on a loaded machine nothing breaks (sleep only lengthens), but each costs 1.1 s and the tests encode a real-clock dependency; the same scenario can be done with an injectable `now`. The draft 30 s timer and toast fades are driven by `run_steps` frames rather than sleeps, which is good. Fix: inject the clock (the accounts `now()` helper at `ui/accounts/mod.rs:124` is already a seam).

[Important] The 12 ignored editor/sync/format tests are of two kinds, and three have no stated trigger - the screenshot tests (`app_*_tests.rs`, 8 of them, wgpu render, documented in README line 139) and download tests (fonts, menus) are fine. But `swaps_state.rs:991`, `ui/bank/mod.rs:917`, `ui/swaps.rs:1757` (item-cache based, `#[ignore]` without a reason string, they read `%LOCALAPPDATA%/bankstander/cache/items.json` at `swaps_state.rs:973`) and `osrs-formats/src/prefs.rs:418`, `osrs-items/src/lib.rs:594` are bare `#[ignore]`. They depend on a developer's private cache or real saved files and so can never run in CI. Fix: add reason strings; where possible commit a small fixture.

[Important] Desktop on Linux/macOS stores data in the temp dir - `crates/bankstander/src/lib.rs:53-55`: `LOCALAPPDATA` else `std::env::temp_dir().join("bankstander")`. On Linux/macOS drafts (unsaved work), the item cache and `log.txt` go to `/tmp` or `$TMPDIR`, which is cleared on reboot, so the "drafts survive a crash" promise silently weakens. The README only documents Windows, so this is a claim-vs-reality gap rather than a regression. Fix: use `dirs`-style data dirs (`XDG_DATA_HOME`, `~/Library/Application Support`) or state "Windows only" explicitly.

[Minor] Phone-side diagnostics need adb - `README.md:243` (`adb logcat -s bankstander:*`). There is no in-app log view or "copy diagnostics" action on Android and no file log there (the `file_log` is desktop-only, `lib.rs:49-58`). A failure on the phone away from the PC leaves only the on-screen toast/Results text. The log lines never include typed text (good for privacy), so exporting them would be safe. Fix: optionally mirror the file log to the app's cache dir on Android and add a "Share log" entry.

[Minor] File log opens/creates the file per line and rotates by rename without handling the Windows case where another process (a viewer, the editor opened twice) holds `log.txt` - `crates/bankstander/src/file_log.rs:32-41`. The rename error is propagated and ignored, so logging simply stops until the lock is released; the file may then exceed 1 MB. Harmless, but two app instances also interleave and rotate each other's file. Fix: acceptable as is; note it.

[Minor] Release/rollback story is informal - README 226-241. `adb install -r` upgrades only with the same signing key (the README correctly says to reuse the keystore; losing `%LOCALAPPDATA%/bankstander/signing` means the user must uninstall, losing drafts in the app's data). There is no downgrade path (`adb install -r -d` needed for an older APK; versionCode comes from the workspace `0.1.0`, so every build has the same versionCode and the system treats a rebuild as same-version - `-r` works but Play-style monotonic codes are absent). Data compatibility is handled well: drafts carry a format version line (`drafts.rs:32`) and older drafts are still read (`drafts.rs:29,54`); game files are backed up before every save so an old build can restore. Fix: no change needed beyond a README sentence on `-d` and on backing up the keystore.

[Minor] Locale/time-zone behaviour is correct but untested across zones - backups are named in UTC with a trailing `Z` (`backup.rs:16-23`), the "Last saved" and Results stamps use `chrono::Local` (`ui/accounts/mod.rs:113-126,723`), and `last_saved` is generic over `Tz` so it is testable. Backup parsing imports `LocalResult`/`Offset`, i.e. DST gaps are considered. The chrono unmaintained advisory is deliberately ignored in `deny.toml`. Failure scenario that remains: backups created by an older build that used local time (if any) would be mislabelled; the code reads both? Not verified. No test sets `TZ` to a DST zone on the rendered date strings.

[Minor] Path encodings - non-ASCII user folders are fine for Rust std on Windows (UTF-16 via `OsString`). `to_string_lossy` is used when building shell command strings for `su` (`accounts.rs:265`, `delete.rs:10`, `layout.rs:223`); a non-UTF-8 path on Android would be altered (U+FFFD) rather than failing. Game paths are ASCII in practice (`/data/data/com.jagex.oldscape...`, `Documents/bankstander`), so low risk. The scripts are tested with spaces and apostrophes (`sh_scripts_behave`, "a b/c/it's"), which is good.

[Minor] `min_sdk_version = 26`, `target_sdk_version = 34` (`bankstander-android/Cargo.toml`): targeting 34 while Android 15/16 exist is fine for sideloading, but scoped-storage and `su` variants (Magisk, KernelSU, APatch) are only simulated. The code explicitly copes with KernelSU's unkillable escalated `su` (`rootshell.rs:164,613`), which is good, but there is no list of tested devices or su managers in the README.

[Minor] README says the workspace tests take "about a minute warm" (line 66) and cargo-apk v0.10.0; observed 45 s. The `sh_` ignored tests take over 3 minutes (the `sh_su_spawn_counts` test ran over 60 s alone), which is not mentioned and makes "run them before release" unattractive. Fix: note the duration or trim the test.

## 3. Strengths

- Tests check behaviour, not existence: names like `a_failed_check_is_listed_not_taken_for_no_conflict`, `push_never_treats_a_failed_stat_as_missing`, `failed_save_first_leaves_no_restore_behind` assert outcomes and error text. Failure paths (failed reads, writes, listings, su refusal, deaf shell) are systematically covered through MemFs failure injection and fake `su` scripts.
- UI tests drive real screens headless via egui_kittest, including phone and adaptive layouts; test logger captures log lines so logging is itself asserted (`drafts.rs:912`, `lib.rs:186`).
- `write_atomic_with` writes a temp, `sync_all`, renames, folder-syncs on Unix, refuses symlinks, and removes the temp on failure.
- Panic hook + `catch_unwind` on workers and at the JNI boundary (`android.rs:51`); logs never contain user-typed text.
- Reproducible toolchain pin (`rust-toolchain.toml`), signing key and password kept outside the repo and passed by env var, `.gitignore` excludes live sync data and backups, `cargo deny` + THIRD-PARTY-NOTICES in place.
- Config changes handled in place on Android (no activity recreation), protecting unsaved edits.

## 4. Not checked / could not verify

- Real device behaviour: Android `su` variants, JNI, Java UI, rotation, densities, low-memory kills. No APK build or run was attempted (read-only, no launching).
- Linux and macOS builds (only Windows GNU toolchain used here).
- `cargo audit` is not installed. `cargo deny check` was run: advisories, bans, licenses and sources all ok.
- Whether older builds named backups in local time (so mixed-name parsing was not verified).
- Flakiness under heavy parallel load: only three runs on an otherwise quiet machine; other reviewers' builds were running concurrently, which did not cause failures. Both `-p bankstander` re-runs finished: 705 and 704 passed, 0 failed. The `osrs-formats` ignored test `local_file_roundtrips` fails when run with `--ignored` because it needs `OSRS_PREFS_CHECK` (a one-off check, by design; it does have a doc comment saying so).

---

## Review 7: does it serve the user, and process and context

## 1. Verdicts

- UX: good. File and root work runs on worker threads (spawn helper, jobs with a "Copying…"-style strip, a job strip on each screen). The backup list is read inside a job (ui/accounts/mod.rs:1727). The default for Keep backups is Forever (nothing deleted), and the first-run and no-root paths have explicit messages ("Check again", the mount-namespace note at osrs-sync/src/rootfs.rs:488). Weak point: a few error strings are technical or not specific.
- Accessibility: good for desktop. The contrast test in theme.rs covers muted text on the fills, DANGER, HEADING, WARNING, the primary-button labels and control edges at 3:1. The touch target is 48 dp (TOUCH, with a test). Keyboard: Ctrl+S, Ctrl+F, Ctrl+Z and Ctrl+Shift+Z, Ctrl+number for screens, Esc and Back, arrow keys in Swaps, and explicit focus requests. The phone has no screen reader (documented limit). The phone-only Java text field overlay is the only thing TalkBack sees.
- Internationalization: English only, hard-coded, which is fine for a personal tool. Plurals are handled in the places I checked (change_words, "account{s}"). Dates use chrono local time. A fully localized build would need a string table, since strings are inline `format!` calls across app.rs and ui/**, and plural and date handling per locale. Glyph coverage: every pixel family ends in egui's default font chain, so non-ASCII does not give boxes for the common Latin range. Swap and tag text that is not Windows-1252 is refused at save (see finding 1).
- Fitness for purpose: it covers the whole flow (open, edit, save, copy, restore, drafts, undo, sync status). The gaps are minor and are listed below.
- Developer experience: the toolchain is pinned, the README is detailed and `cargo deny` is wired up. Setup is very machine-specific, there is no CI, and there are no build scripts in the repo.
- Compliance: fine for personal use. Pixelify Sans is OFL with OFL.txt shipped, and THIRD-PARTY-NOTICES.txt is generated and shown in-app. RuneLite and Scim.GG (BSD-2 and MIT) are credited. The wiki data and the RuneScape fonts and menus come from the user's own network fetches and are cached locally, not shipped. I could not confirm Jagex's terms (see section 4).

## 2. Findings

1. [Minor] The save refusal for unencodable text does not say which text or where. app.rs:984 builds "Can't save: text that can't be written as Windows-1252" from session.rs:21-27, which drops the offending string that `FormatError::Unencodable { text }` carries (osrs-formats/src/lib.rs:45). Scenario: the user pastes an item name or bank tag with a curly quote or an emoji, saves, and gets a refusal with no indication of the tag or line. "Windows-1252" is also jargon. Fix: include the text in the toast, for example "Can't save: 'Ring ★' has a character the game can't store (letters, digits and common punctuation only)." Better still, validate at entry time in the tag and swap fields.
2. [Minor] No screen reader on the phone (README "Known limits"). TalkBack only reads the native text fields and the add dialog. It is a documented limit of cargo-apk without Java packaging, and the accessible names serve Narrator and NVDA only. If it ever matters, the fix is to ship the AccessKit Android adapter classes through the existing in-memory dex path.
3. [Minor] The root failure strings are terse: "su read failed", "su stat failed" and "su listing failed" (osrs-sync/src/rootfs.rs:148, 194, 336) are developer terms. If they reach a Results line, "su" means nothing to a non-technical user, although this user is technical. Fix: prefix with "Root access failed:" and keep the detail after it.
4. [Minor] There is no CI and no remote. The README says to run the tests, the ignored bash `sh_` tests and `cargo deny` by hand before each commit. Nothing enforces it, and there is no off-machine copy of the repo. Fix: a pre-commit hook or a small `scripts/check.sh`, and a private remote.
5. [Minor] Onboarding is tied to this PC. The README hard-codes C:\msys64, the JDK path, Android 34 and NDK 26.3 paths, a user-level `ANDROID_SDK_HOME` workaround and a long list of per-shell exports. The build exports exist only as README prose (there is a `target/build_apk.sh`, which is untracked and git-ignored). Fix: commit a `scripts/build-apk.sh` with the environment setup, so a new shell needs one command.
6. [Minor] Wiki item data (CC BY-NC-SA 3.0) is fetched at run time and cached with `items.json`. The app shows no attribution for the Wiki or RuneLite icons, only the Licences screen for code and fonts. For personal, non-commercial use this is fine. If the app is ever shared, add a "Data: OSRS Wiki, RuneLite" line under Licences.
7. [Minor] Fitness-for-purpose friction (judged from README and design, not by running the app):
   - Bank tags and layouts are per account and local only. Copy settings does cover them (it can copy preferences2 as it is), but there is no per-tag merge between accounts, so copying replaces the target's tags wholesale.
   - Push refuses while the game runs, and Force close game exists on the phone only. On the PC the user has to close the client by hand.
   - The "changed since last sync" warning has no coverage for a file's first sync (stated in the README).
   - The phone needs root, with no fallback. That is a design choice.

No Critical or Important findings in this group.

## 3. Strengths (do not change)

- Contrast, touch size and focus handling are pinned by tests (theme.rs tests, `touch_is_48`).
- Keeping every backup by default, with a deletion preview and confirmation before any pruning, is the right default for a data-loss-averse user.
- Work is off the UI thread, with a job strip, close-while-running handling ("Will close when this finishes") and a log that never stores typed text.
- A clear root and mount-namespace diagnosis with "Check again".
- Licensing hygiene: cargo-about and cargo-deny share one allow-list, the OFL text ships with the font, and the BSD and MIT notices are in-source and in the generated notices file.
- A pinned toolchain (rust-toolchain.toml with the Android target), a documented ICE retry note and a documented log location.

## 4. Not checked or unverified

- I did not run the app, the UI tests or `cargo deny`/`cargo audit`, so the clean state of the dependency licences is taken from the config only.
- I did not enumerate every plural or count string. Spot checks found correct handling.
- I did not measure glyph coverage of the RuneScape or Pixelify fonts for non-Latin account names or item names. The fallback chain should cover most of them, but the pixel faces may render some CJK or symbols from the system default font, which would look different.
- Jagex's terms: I did not read the current rules. Editing the client's own preference files while the game is closed has no automation or gameplay effect (it is the kind of change the in-game settings make), and rooted devices may fall under Jagex's mobile-client terms, which I could not confirm. Treat that as a personal-risk note, not a verified finding.
- GDPR: the log excludes typed text and the account IDs live only in local files, with no third-party transmission apart from fetching item data and the cache index. Nothing more matters for a personal tool.
- TalkBack behaviour and real-device touch ergonomics, on a phone.
