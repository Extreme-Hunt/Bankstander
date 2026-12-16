# SDD ledger — plan: docs/superpowers/plans/2026-12-16-review-fixes.md
Spec: docs/reviews/2026-12-16-full-review.md. Base: e52ccfb.
Ruling: plan decision 1. **Keep my edits = three-way merge.** preferences2.dat: start from the file on disk now and apply only the user's changes (relative to the session baseline) per area: bank tags/layouts (keys 0x0565–0x05b3 and their records) and the hidden ground items list (kind-3 tail). Any other game setting comes from disk. Swap files: merge by line keyed by `same_menu` — lines the user changed/added/removed apply to the disk version; untouched lines come from disk. Ask "Keep my edits / Use the game's" only when the same tag/list/line changed on both sides; then "Keep my edits" takes the user's version of only those records. The dialog wording says what happens; a backup is still made first.
Ruling: plan decision 2. **Damage check matches the parser.** `looks_damaged` accepts a `1\r` header (CRLF); keeps the final-newline check (it catches a game mid-write). A BOM stays rejected (the parser rejects it too). The real PC client writes LF (checked on this PC).
Ruling: plan decision 3. **Backups default stays Forever.** The user chose "forever or the last N (N ≥ 5)"; changing the default could delete backups. Not changed.
Ruling: plan decision 4. **CI = a local check script + pre-commit hook.** The repo has no remote; a hosted CI file would never run. `scripts/check.sh` runs fmt check, clippy, tests, `cargo deny check`, and `cargo apk check` when the Android env is present; `scripts/install-hooks.sh` installs it as a pre-commit hook (opt-in).
Ruling: plan decision 5. **Linux/macOS data dir:** `$XDG_DATA_HOME/bankstander` (else `~/.local/share/bankstander`) on Linux, `~/Library/Application Support/bankstander` on macOS; Windows unchanged (`%LOCALAPPDATA%`). No new dependency.
Ruling: plan decision 6. **AccountsScreen split:** steps 1–2 of the review's three (controller owns jobs + session lifecycle; AccountsScreen becomes UI over it). Settings sections move to `ui/settings`. The `App ↔ accounts` import cycle goes.
Ruling: plan decision 7. **Not changed (rulings):** `swaps.rs` split (view reads private editor state — after this plan if still wanted); icon texture eviction (bounded by items shown, ~1–2 MB); ureq 2.x (no advisories); jni 0.21 vs 0.22 duplicate (bump when next touching android.rs); phone screen reader (documented limit); i18n (personal tool).
Ruling: the real PC client writes LF swap files (checked on this PC) — the CRLF finding stays Important (hand-edited files), not Critical — cost: none.
Task 1: dispatched (BASE e52ccfb, opus)
Ruling: synced.txt unparsable record stays overwritten — already treated as empty everywhere; pinned by damaged_record_is_ignored — cost: none.
Ruling: tag merge covers all 20 slots (to 0x05dd), not the plan's 0x0565–0x05b3 typo — cost: none.
Ruling: tag order is one merge unit (both adding tags asks) and hidden ground items merge adds/removes without asking — conservative/lossless — cost: an occasional extra question.
Ruling: a clean merge saves with a toast, no dialog — Decision 1 — cost: none.
Task 1 fix round 1: 6e61b61 (Important + Minors 1-4; Minor 5 a note)
Task 1: complete (commits e52ccfb..6e61b61, review clean)
Task 2: dispatched (BASE 6e61b61)
Ruling: merge_with_disk is the one documented exception to Session::commit (a re-read, not an edit) — cost: none. Note for Task 4: repo isn't rustfmt-formatted; the check script must not gate on fmt unless Task 4 formats the tree in its own commit.
Task 2: complete (commits 6e61b61..d3338af, review clean; 4 Minor carried to final review)
Task 3: dispatched (BASE d3338af)
Ruling: dialog contents live in the controller (job results open them; idle() depends on them), screen draws them — cost: none. Toast/RsFonts plain-data imports from ui stay for now — cost: a cheap follow-up.
Task 3: complete (commits d3338af..6aa490f, review clean; 5 Minor carried to final review)
Task 4: dispatched (BASE 6aa490f)
Task 4: complete (commits 6aa490f..c0368fc, review clean; 5 Minor carried to final review)
Task 5: dispatched (BASE c0368fc)
Task 5 fix round 1: 4202d8e — verified by controller (6-line diff: todo R10 removed, comments fixed; save_error area match documented). Ruling: save_error area guess kept, documented — FormatError carries text only — cost: a tag named like a hidden ground item is described as a ground item.
Task 5: complete (commits c0368fc..4202d8e, review clean)
Final review: dispatched (e52ccfb..4202d8e)
Ruling: draft format v2 stores the opened-from bytes so restoring over a changed file merges (Keep-my-edits machinery); v1 drafts keep whole-file restore + warning — the gap is the same data-loss class as review finding 1 — cost: drafts ~2x size (KB), an older build refuses a v2 draft.
Final fix wave: 6d8c8a5, 37e5bbf (draft v2 merge, reviewed: 1 Important), c179ee3 (fixed, verified by controller). Plan complete.
