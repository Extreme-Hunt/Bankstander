# UX overhaul — all rulings (for the end-of-project discussion)

## Design & plan stage
- Ruling: copies in current/ kept as hidden snapshots — avoids changing osrs-sync for no visible gain — cost: leftover folder on disk.
- Ruling: Save has no confirm; toast with Restore — backup is the safety net — cost: one more tap to undo a bad save via Restore.
- Ruling: game files changed while open → quiet reload if no edits, Keep mine / Use the game's dialog if edited — cost: one dialog in a rare case.
- Ruling: Restore uses the game-files backup round, not the copy's — cost: none known.
- Ruling: Escape-closes-modes deferred to step 3; Push's error left in place (Push removed in step 2).

## Step 1
- Ruling: T1's revert-by-hand test may use any edit+manual revert that returns bytes to baseline — the point is dirty()-driven Save state — low cost if wrong.
- Ruling: T5's constant assert is kept alongside the real text-field height test — the constant is the spec value (48), on-device check via APK — trivial cost.
- Ruling: T1 Save follows Session::dirty(), which uses changed-marks, not bytes; hand-reverted edits stay "unsaved" in step 1 — the byte-compare count is spec'd for step 2/3 (change count) — cost: Save stays enabled after a manual revert until step 2.
- Ruling: removing unused widgets::confirm accepted (dead code after bank moved to danger_dialog) — cost: none.
- Ruling: T2 moves the Sync confirm's drawing to App::frame_ui so Ctrl+S works off the Sync screen — the plan wrongly assumed confirms already drew on every screen; step 2's session bar needs the same — cost: a confirm opened on Sync now also shows if the user switches screens (it's modal, so they can't).
- Ruling: T3 Android's native add dialog doesn't show LIMIT_NOTE — native picker is out of scope for the egui note; revisit in step 4 visual pass — cost: phone add list silently caps at 50.
- Ruling: T3 extended to AndroidUi.java (native add dialog: "Clear search" + limit note) — spec's add-dialog items apply to the phone, the primary platform; brief only listed Rust files (plan gap) — cost: a Java change in step 1. Supersedes the earlier LIMIT_NOTE-native ruling.
- Ruling: T3 ⚠️ phone width — require new_tag_error test at 412x915 too — confirms the guard on the phone — small.
- Ruling: underline_tabs gets no focus ring in step 1 — brief lists five widgets; step 4 restyles tab levels and should add it — cost: no keyboard ring on sub-tabs until step 4.
- Ruling: T5 pads desktop TextEdit margins to reach min height (egui 0.35 ignores min_size height for TextEdit) — achieves the spec's 'text fields at least touch height' — cost: slightly taller desktop fields (32).
- Final review step 1: approved, no fixes needed. Workspace tests all green; APK built from 1afde8a and sent.
- Carry to step 4: limit note shows at 49 matches + extra row (base on search hit LIMIT); exactly-50 wording; bank error clear on New tag open/close; segmented focus ring overpaint; underline_tabs ring.
- Carry to step 2: Discard-and-open danger test; T2 focus_search lingering flag; request_save idle list duplication (rewritten in step 2).

## Step 2 (planning)
- Ruling: accessible names use visible labels ("· Personal"); Results log keeps u0/u10 — cost: screen readers don't hear the profile tag.
- Ruling: Settings is a non-tab screen behind a gear; Back from Settings → Accounts — cost: one more tap to reach Settings.
- Ruling: desktop keeps "Open folder…" and the backups-folder chooser in Settings — cost: none.
- Ruling: "coming back to the app" = egui viewport focus regained (fallback: Android lifecycle) — cost: a missed reload if the platform doesn't report focus.
- Ruling: change sheet as a small modal listing non-zero areas with Discard as a danger action.
- Ruling: Copy's job refreshes the source's copy (pull_account) then pushes; Backups… lists only round-1 (game-file) sets.
- Ruling: T9's old-word sweep excludes the Results log.

## Step 2 (execution)
- Ruling: T1 reuses Refused::UnknownAccount for removed accounts — the UI only offers Copy from listed (non-removed) accounts, so the wording is unreachable in practice — cost: odd wording if reached.
- Ruling: T2 adopt_saved recounts 1 per still-edited file — edits since the snapshot can't be told apart — cost: count may undercount after an edit-during-save.
- Ruling: T3 session bar beside the tabs ≥760 pt, second row below otherwise; job strip at the very bottom (below action bars); toasts 72 pt above bottom — accepted, step 5 (adaptive layout / bottom nav) re-places all three — cost: strip under the action bar on phone until step 5.
- Ruling: T3 Force close offered on the phone only (desktop: Retry only), matching the existing Force close button which is phone-only — cost: desktop users close the PC client by hand.
- Ruling: T3 minors 1 (toast actions usable under a modal) and 2 (eviction can drop a Failed toast) carried into Task 4, which touches toasts — cheap and user-visible — cost: slightly bigger Task 4.
- Ruling: T4 now() truncated to whole seconds so a save's time matches its backup name — required for toast Restore — cost: none.
- Ruling: T4 backups-only accounts: restore_to_game refuses before writing; Backups… read-only with "There's no game folder for this account, so these can't be restored." (my wording; spec silent) — cost: can't restore an orphaned backup into the game.
- Ruling: T4 Backups… list — replace the round-1 filter (plan-mandated, wrong: pull's copy sets are round 1, restore's game set is round 2) with: list every set, collapsing sets taken in the same second whose files are byte-identical into one row (live-first keeps copy == game, so a save's/restore's two sets normally collapse) — every row is a distinct earlier state, all restorable into the game — cost: a pre-pull copy state can be offered (it is a real earlier state of that account's files).
- Ruling: T5 wording not in spec accepted for now ("has unsaved edits" question, Remove note, Keep backups note, "No other accounts on this device.", "Not copied: the game is running") — step 2 final sweep reviews copy — cost: small wording changes later.
- Ruling: T5 ⚠️ library report text ("pushed/pulled/Push/Pull") — covered by extending Task 9's wording sweep to osrs-sync report lines that reach Results/toasts — cost: old words in failure text until Task 9.
- Ruling: T5 a Copy target that was never saved/copied has no sync baseline, so no conflict warning is possible for it — its files are still backed up before the copy; making push record a baseline for copy-less targets is left for the final review to weigh — cost: one unwarned overwrite per never-synced target (restorable).
- Ruling: T6 SettingsScreen::ui takes ws (Open folder… needs the unsaved check) — necessary deviation — cost: none.
- Ruling: T6 failure toasts with Details (+Force close on phone) for refusals now that Results lives in Settings — consistent with the spec's "results become toasts" — cost: none.
- Ruling: T6 "No game folder here" (implementer wording) for a card with only an old copy — accepted pending Task 9 sweep.
- Ruling: T6 ⚠️ opening another account with unsaved edits offers "Save first" (save, then open) besides "Discard and open" — the spec says "save or discard first" — cost: one more button in that dialog.
- Ruling: T6 open-another dialog title becomes "{account} has unsaved edits" (Save first primary) — fits the new choice — cost: none.
- Ruling: T7 last account — eframe storage "last_account" on desktop, last_account.txt beside drafts on Android (no eframe persistence there) — cost: none.
- Ruling: T7 coming back = focus false→true (winit Android reports focus on resume) — cost: if a device doesn't, no quiet reload on return (save still checks).
- Ruling: T7 reload toast names the areas of each reloaded file — accept; Task 9 wording sweep may narrow — cost: slightly longer toast.
- Ruling: T8 accessible names for repeated segments: filter "Show {label}", New swap tab "New swap: {label}"; sub-tabs "Swaps file"/"Shift-click swaps file" — visible words unchanged — cost: screen-reader phrasing differs from visible words.
- Ruling: T8 NPC/object New swap tab prefers the NPC/object menu for a name that is both — gives the tab a meaning — cost: small plumbing through default_menu.
- Ruling: T9 card "Missing {file}" uses words ("Missing shift-click swaps file"/"swaps file"/"settings file") — matches step vocabulary — cost: none.
- Ruling: T9 "No game folder here" → "Not found in the game on this device" — removes an old word — cost: none.
- Ruling: T9 osrs-sync report text reworded (Copy/Save vocabulary), Results keeps u0/u10 only — cost: osrs-sync tests updated.
- Ruling: T9 Results keeps real paths ("-> current/u0-…/") and the Backups dialog shows its real folder path — paths are facts users may need to find files; exempt like u0/u10 in Results — cost: old folder names stay visible inside paths.
- Ruling: final fix wave = Critical 1, Important 1-5, Minors 2,3,4,5,7 (hide session bar on Settings per plan),8b (draft restore updates last_account),9 (leftovers incl. "Backups folder" wording),10; Minor 1 (dirty vs changes) → step 3 with undo; Minor 6 (toast over modal) → step 4/5; Minor 8a (card "Last saved" line) → step 4 — cost: step 3 must do Minor 1 first.
- Ruling: osrs-sync pull/pull_pc/pull_conflicts/push_conflicts with no production caller are deleted (tests with them) unless a test-only helper still needs them — no out-of-tree users — cost: re-adding if a CLI ever wants them.
- Ruling: final fix — game_set_of deleted (toast Restore carries the save's own backup paths); a returning disk check skips an empty/unknown-format game file and retries next time — cost: such a file isn't reloaded until it parses.
- Ruling: the Save-check regression is a safety-invariant breach — fixed in one targeted round (edited kinds: any difference from original, damaged or not, is a conflict); BackupThere fallback fixed in the same round (cheap); queued-toast-later minor parked — Restore/Force close still confirm; Retry only re-saves — cost: a Retry may run a moment later than tapped.
- Final review step 2: with fixes (1 Critical, 5 Important) → fixed in f02424a, deb62e8, e728c65, 935980b; re-review clean. Tests: editor 503, osrs-sync 221.
- Carry to step 3: Minor 1 dirty() vs changes() (in step 3 Task 1); T2 adopt_saved recount label (Task 1); focus_search lingering (Task 2).
- Carry to step 4: card 'Last saved' line; toast over modals placement; T3 sheet title; T6 Backups… without backups, untested card lines; T8 pencil wrap; T9 sweep gaps & 'Personal copy ->'.
- Carry to step 5: strip/toast placement; alt-tab read job Busy.

## Step 3
- Ruling: undo stack lives in Session (cleared naturally by load; explicitly by discard/reload_kinds/adopt_saved) — one owner, survives screen changes — cost: Session grows.
- Ruling: dirty() becomes baseline-aware (cached per revision) instead of moving callers to changes() — one notion of unsaved everywhere — cost: an encode per revision.
- Ruling: the app watches Session::take_snack() after layout to push the Undo toast — no threading of toasts into screens — cost: snack text built at the write point.
- Ruling: redo has no button (Ctrl+Shift+Z only) — spec names only an Undo button — cost: no redo on the phone.
- Ruling: Remove from list → no confirm, toast with Undo (PutBack) — spec: it can be reversed — cost: none.
- Ruling: at 250 ms hold the item arms; a move then drags; still until 500 ms opens the menu and disarms — reconciles the two timings — cost: none.
- Ruling: bank swaps panel chip tap also opens the editor — same LineEditor, consistent — cost: none.
- Ruling: desktop Escape closes the innermost mode but never changes screen or backgrounds — Escape isn't navigation on desktop — cost: none.
- Ruling: dialogs that ignore backdrop taps: Copy settings, Delete (tick), Keep backups (custom) — they hold choices — cost: none.
- Ruling: T1 Keeper::offer keeps a clean session for the same source so the next flush removes the draft — needed once undo can return to baseline — cost: none.
- Ruling: T1 temporary dead-code allows on undo/redo/can_*/take_snack — Task 2 must remove them — cost: none.
- Ruling: T1 minors 1 (stale draft after hand-revert then open another) and 2 (adopt_saved bank-only/both tests) carried into Task 2 — cheap, user-visible — cost: slightly bigger Task 2.
- Ruling: T2 toast Undo gets a distinct accessible name "Undo {snack text}" (visible "Undo") — Step 1 distinct-names rule — cost: none.
- Ruling: T2 "Remove from list…" drops the "…" now that it opens no dialog — the ellipsis promises a dialog; the spec table predates the change — cost: none.
- Ruling: T2 Remove-from-list toast lasts 5 s like the snack — same undo affordance — cost: none.
- Ruling: T2 ⚠️ delete-tag snack reads 'Deleted tag "X"' (spec example is Removed "Bucket") — "deleted tag" says what happened to a tag — cost: none.
- Ruling: T2 toast Undo bound to the snack's session revision (ToastAction::Undo(rev)); acts only if the open session's revision still equals it — never undoes a different edit — cost: a snack goes stale once any later edit lands (bar Undo still works).
- Ruling: T2 minor 1 (rename row/icon picker kept by index after an undone reorder) fixed in the same round — Enter could rename the wrong tag — cost: none.
- Ruling: T3 armed item shows a thin gold ring in place — cheap visual cue — cost: step 4 may restyle.
- Ruling: T3 hint wording ("drag to reorder" → mention hold) handled by Task 4's hint rewrite — cost: none.
- Ruling: T3 minors 1 (continuous repaint while holding a handle — battery), 3 (tag-strip flick test) and 4 (arm only on the primary button) carried into Task 4 — cheap; the repaint one costs battery on the phone — cost: slightly bigger Task 4.
- Ruling: T4 bank panel hint keeps "The first option is the left-click." after "Tap a swap to edit it; hold to drag." — it's the one fact that explains the order — cost: a longer hint.
- Ruling: T5 Escape during a drag cancels the drag only (doesn't also close a mode) — one key, one effect — cost: small check.
- Ruling: T5 closing the rename row via Back surrenders the text field's focus — a hidden focused field could keep the phone keyboard up and blocks Ctrl+Z — cost: none.
- Ruling: T5 no explicit surrender_focus — egui drops focus from a field that stops being drawn; the extended test proves it — cost: none.
- Ruling: step 3 final minors 1,2,4,5,6,7,9 folded into step 4 Task 6 (cheap, user-visible) — cost: bigger step 4 Task 6.
- Ruling: minor 3 (a reload of one file clears all undo history) kept as the spec says — changing it is a spec decision for the user — cost: a game rewrite of prefs on return wipes unrelated swap undo.
- Ruling: minor 8 (bank Back closes rename before the panel's line editor) kept; revisit with the step 5 pane — cost: none.
- Final review step 3: ready to merge (0 Critical/Important); tests editor 559.

## Step 4 (visual pass) — e13af6d..bd28c37
Ruling: readable sans = bundled Ubuntu (today's fallback), no new font — spec leaves it to the builder; avoids a new licence — cost: Ubuntu-Light may read thin on some phones.
Ruling: SMALL_SIZE 12 → 13 — review M8 (small text ≥ 13) — cost: slightly longer meta lines.
Ruling: open card with unsaved edits shows the amber pill; gold edge stays as selection — spec "one unsaved treatment" — cost: none.
Ruling: sprite 2× decided in physical px (cell*ppp ≥ 72) and cell cap raised 60 → 80 pt — the spec's px threshold on high-dpi phones — cost: larger cells on wide desktop windows.
Ruling: item fallback = first letters of up to two words ("Ra"), "?" if unknown — review L1 — cost: none.
Ruling: filters become separate pills (swaps filters, New swap kinds); Keep backups/label length stay segmented — they're choices, not filters — cost: none.
Ruling: toasts hidden (timers paused) while a modal is open — resolves toast-over-modal — cost: a toast may appear late.
Ruling: card "Last saved" from the newest backup set (backups are made on every save) — no stored save time exists — cost: a restore also counts as a save time.
Ruling: Results copy line "{label} copy -> …" → "{label}'s settings -> …" — "copy" read as a noun/verb clash — cost: pins updated.
Ruling: long swap names truncate with "…" (tooltip has the full name) so ✎ stays on the row — cost: long names cut.
Ruling: T1 card account name and the New swap name label become sans (spec: account names/data are sans); bank side-panel header and Results run title stay pixel (titles) — cost: none.
Ruling: T1 Android native dialogs keep RS Plain text (Java not in scope here) — revisit in Task 2's Look mirror — cost: phone native dialogs stay pixel for now.
Ruling: T1 chip menu-closing click no longer counts as a tap (widgets::menu/tapped) — real bug found by the wider chips — cost: none.
Ruling: T1 item names in tooltips are data → tooltip title for items uses sans; chrome tooltips keep pixel — cost: none.
Ruling: T1 game size stays 15 pt (not the review's 16) — keeps chip metrics and phone fit — cost: chips slightly smaller than the review's scale.
Ruling: T1 PRIMARY_HOVER lightened now (not left for Task 2) — hover must never be darker than rest — cost: none.
Ruling: T2 hover edge on controls must be brighter than idle EDGE_CONTROL — use LABEL #c3a777 for hovered control edges (HOVER_EDGE kept for passive hover only) — cost: none.
Ruling: T3 bank grid cells exempt from the 48 dp sweep (8 columns fill the width, ~41 pt on phones; hit areas touch edge to edge) — matches the game's grid — cost: slightly small targets on narrow phones.
Ruling: T3 halfway spacing values round up (6→8, 10→12) — cost: slightly airier layout.
Ruling: T3 minors carried into Task 4: leftover raw gaps (dialogs.rs gap 4, tick_row gap 8) → tokens; phone_touch_for_test returns a restore guard; grid-cell exemption narrowed to grid item targets; misplaced theme test doc; duplicate ICON_INSET → one — cheap — cost: none.
Ruling: T4 segmented (screens + Keep backups/label length choices) uses the pixel label face; filters are sans pills with SELECTED_FILL + TEXT ink, EDGE_CONTROL edge, no gold — spec: filters sans, no gold edge — cost: none.
Ruling: T4 minors (rounded focus ring on pills, pill keyboard+Enter test, 8 real filters at 360 px test, stale segmented_named doc) carried into Task 7's fix pass — cost: none.
Ruling: T5 sprites at floor whole-pixel scale even when that leaves ~68% of the cell (e.g. 27 pt in 40 pt at 2.625 ppp) — crisp pixel art, close to the game's ~75% sprite/cell ratio — cost: items look a bit smaller on some phones; a 3× would overflow.
Ruling: T5 "+" tag ink LABEL (gold only for selection/focus); Java keeps its own MUTED constant equal to theme::MUTED (no Look field) — cost: two places to change MUTED.
Ruling: T5 minors carried into Task 6: herb labels in the grid get rect.shrink(1.0); row-icon tooltip senses clicks so touch shows "Item {id}"; sharpen tests (painted 72x64 image, empty_cells drop asserts, filled-cell drop target box) — cost: none.
Ruling: T6 "Last saved" from the newest backup even if a no-change save makes none — a save that changes nothing leaves the time as is — cost: card may show an older time after a restore+save.
Ruling: T6 date format "Last saved 12 Dec · backed up" for older days (time only for today) — shorter on phones — cost: no time for older saves.
Ruling: T6 only the toast's Undo reopens a removed session; "Bring back" in Removed restores without switching screens — cost: none.
Ruling: T6 minors carried into Task 7: duplicate doc line add_dialog.rs; closed_by_remove reset on every removing job; snack Undo during a Save shows "Nothing to undo: saved since" toast; filled_cell test asserts the swap; plus T4 minors (rounded pill focus ring, pill keyboard+Enter test, 8 filters at 360 px test, stale segmented_named doc) — cost: none.
Ruling: T7 pixel faces keep crisp whole-em snapping (16·k px) even where it rounds 15 pt down to 12.2 pt at 2.625 ppp — blurry pixel fonts are worse; same size the user has used so far — cost: game words look smaller than the 15 pt sans on such phones (device check for the user).
Ruling: T7 disabled primary uses EDGE_CONTROL at 50 % (not gold) — gold is for selection/focus only — goes into the final fix wave — cost: none.
Ruling: T7 "●"/"▾" → "•"/"⏷" (glyphs missing in bundled fonts); session pill name "• n changes" — cost: pins updated.
Ruling: FR native Android text field + add-dialog data/prose (names, ids, hint, limit note) use the system sans (Typeface.SANS_SERIF) at the body size matching egui's sans; dialog title/buttons stay RS — type roles must hold on the phone and the field must not change face when typing starts — cost: Roboto vs Ubuntu differ slightly in shape.
Ruling: FR small bank tag header count vs game face size left as a device check — cost: none.
Ruling: FR toast stack shifting one frame when an older toast expires (a tap can miss) carried to step 5 with toast placement — cost: a rare missed tap on a toast button.
Ruling: FR cross-account snack Undo after another account's save: toast goes, nothing changes, no message — cost: silent no-op in a rare path.

## Step 5 (adaptive layout) — cb95275..72d29c1
Ruling: plan decision 1. **Size source.** `Size` is computed from the safe rect (insets removed) in `App::layout` and passed down in a `Room`. Later tasks add the top-bar action slot and the job label to the `Room`.
Ruling: plan decision 2. **Medium below 840.** Spec gap: Medium has the pane only from 840. Between 600 and 839, the line editor opens as the full-screen page, as on Compact.
Ruling: plan decision 3. **Medium from 840.** The editor is a fixed right pane (420 pt, at most 50 %). It shows only while a line or New swap is open. The list keeps its chip rows.
Ruling: plan decision 4. **Expanded list pane.** On the left, resizable: default 440, range 320 to 60 % of the width. Its width lives in egui memory, which eframe persists on desktop. No app storage key.
Ruling: plan decision 5. **Dense rows (Expanded only).** One row per line, `row_min()` tall: the sprite, the name, then the options as text ("Deposit-All · Deposit-5 · …", left-click in gold ink, the rest muted, truncated), and the context label at the right. The selected row is SELECTED_FILL with a gold edge. Hold or right-click opens the line menu. There are no chips and no drag in dense rows: moving happens in the editor.
Ruling: plan decision 6. **New swap.** In the pane on Medium ≥ 840 and on Expanded. Inline at the top of the list (as today) on Compact and on Medium < 840.
Ruling: plan decision 7. **Keyboard.** ↑/↓/Enter/Del act only on Swaps at Expanded, and not while typing or under a modal or menu. Del deletes the selected line with the Undo snack and no confirm. Escape closes the editor (existing Back). Ctrl+F on Bank at Expanded focuses the inspector's search.
Ruling: plan decision 8. **Inspector.** Underline sub-tabs "Add items" and "Bank swaps"; width clamp(0.3·w, 360, 480); the icon and New tag pickers take over the inspector, with Close; in Add items a ✓ marks an item already in the open tag; Android keeps the native add dialog below Expanded.
Ruling: plan decision 9. **Bank Back.** Rename, the bank swaps line editor and the New bank swap chooser are mutually exclusive: opening one closes the others. Back closes the one that is open. Then it closes the side panel (Compact/Medium) or clears the selection (Expanded). The inspector itself never closes.
Ruling: plan decision 10. **Accounts at Expanded.** Left column: the cards, at most 560 pt wide. Right column: the open account's details (short name, place, status, "Last saved", changes per area, buttons "Copy settings to accounts…" and "Backups…"). Remove and Delete stay in ⋯ only. With nothing open: "No account open. Tap an account to edit it."
Ruling: plan decision 11. **Ground at Expanded.** `clamp(floor(w / 360), 2, 3)` columns. Each cell has the name with its Remove right beside it.
Ruling: plan decision 12. **Width caps.** Readable width 720 pt for single-column content (Settings, and Accounts and Ground below Expanded); two-column Accounts at most 1200 pt; action-bar primary buttons at most 360 pt, centred.
Ruling: plan decision 13. **Window minimum size.** 360×480: the smallest tested phone width and the `short` threshold, so a desktop window is never Compact and short at once.
Ruling: plan decision 14. **Bottom navigation (Compact).** Text only (no licensed icon set; the pixel fonts lack the glyphs). Five cells: Accounts · Swaps · Bank · Ground · ⚙, each min_touch() + SPACE_S tall; the selected cell has gold ink and a 2 pt gold top line. Ground shows "Ground" with accessible name "Ground items"; ⚙ is named "Settings". (Labels later ruled sans 13, see T5.)
Ruling: plan decision 15. **Top bar.** On Compact it holds only the session bar (no top bar on Settings). On Medium and Expanded it holds the tabs and the session bar in one row. `INLINE_BAR` (760) goes.
Ruling: plan decision 16. **Action in the top bar.** When `short` and not Compact, at any width, the screen's action moves into a 160 pt slot between the tabs and the session bar.
Ruling: plan decision 17. **Job strip.** Directly above the action bar, or above the navigation on screens without one, as spec step 2 says. Toasts sit `SPACE_S` above the topmost bottom chrome drawn that frame.
Ruling: plan decision 18. **Quiet return read.** The focus-return disk check runs in its own slot, which `busy()` does not count: no strip, and Save stays enabled. Any job that starts, Save included, drops it; Save runs its own check.
Ruling: plan decision 19. **Toast stack.** One Area per toast, keyed by a stable toast id. The stack is built from the bottom using each toast's own last height, so when an older toast expires, the newer ones don't move.
Ruling: plan decision 20. **Desktop touch.** The first touch on a desktop touch screen never drags without the 250 ms hold. Scrolling on that very first touch is best effort.
Ruling: bank side panel beside the grid at Medium (600–719 new) only if the fit/overflow test at 600 wide passes; otherwise the bank keeps the bottom panel below 720 via a Room helper (no screen-local breakpoint) — spec 'Medium = today's wide layout' vs fit — cost: Medium not uniform.
Ruling: job strip goes back to the spec's place (above the action bar) — spec step 2 — cost: none.
Ruling: T1 bank panel beside the grid from 720 (bank_side_beside), not all of Medium — at 600/640 cells shrink to 19/24 pt, under the 28 pt minimum — cost: Medium bank not uniform between 600 and 719.
Ruling: T1 Swaps search+filters share a row from 600 (Medium) instead of ~744; the old "short" Swaps header threshold (~600 high) becomes the shared short (<480) — spec size classes — cost: possible crowding at 600–744, checked by overflow tests.
Ruling: T2 desktop first touch already needs the hold — pinned by a test, no code change — cost: none.
Ruling: T2 Ctrl+F with an icon/New tag picker open focuses that picker's search (keeps a half-typed name) — cost: Ctrl+F doesn't jump to Add items then.
Ruling: T2 every inspector drop onto a cell shows an "Added X" Undo snack (even onto an empty cell), like the grid's "Moved X" — consistency — cost: one more toast per drag-add.
Ruling: T3 page shows one "Done" in the action bar (editor row drops its own name/Done on the page) — no duplicate — cost: none.
Ruling: T3 "+ New swap" hidden while its form is open at every size; a line opened in the pane covers New swap, which returns after Done — cost: none.
Ruling: T3 keys blocked while any widget has focus (not only text fields) — egui moves focus with arrows/Enter clicks focused widget; clicks don't take focus in egui 0.35 — cost: after Tab-focusing, keys wait for Escape (row tap now surrenders focus).
Ruling: T4 details-column buttons share names with the ⋯ entries ("Copy settings to accounts…", "Backups…") — same action, one name; the clash exists only while that card's ⋯ menu is open — cost: a screen reader hears two equal buttons then.
Ruling: T4 the Swaps page "Done" is capped at 360 too (same action bar) — cost: none.
Ruling: T4 minors carried into Task 6: tests for Expanded details (Backups… hidden without backups, switching accounts) and Ground Remove+Undo at Expanded; Ground scroll bar outside the readable column like Settings — cost: none.
Ruling: T5 bottom navigation labels use the sans at SMALL_SIZE (13), not a shrunk pixel face — a shrunk pixel font is blurry on 360 pt phones and "Accounts" doesn't fit 72 pt at the crisp size — cost: the bottom nav doesn't use the pixel face the top tabs use.
Ruling: T5 the short-screen top slot stays empty when the screen shows no action (e.g. New swap open) — cost: a 160 pt gap in the top bar then.
Ruling: T5 at Expanded Swaps the job strip spans the list pane (where the action bar is) — cost: a narrower strip on desktop Swaps.
Ruling: T5 one-row top bar needs ≥ 760 (≥ 940 with the action slot); narrower, the slot and session bar go to a second row under the tabs (Size::one_row_top_bar) — measured, no overlap — cost: fixed thresholds measured with test fonts; Task 7 checks with the RS fonts.
Ruling: T6 one egui Area id per toast, never reused (egui keeps a small entry per id) — a reused id would show a new toast at the old size for a frame — cost: a few dozen tiny entries per session.
Ruling: T6 a quiet read finishing under an Accounts dialog still applies (only unedited files, only if nothing changed since it started) — cost: none.
Ruling: T6 minors carried into Task 7: save-after-return test pins the dropped quiet result (game changes an unedited file → one "Reloaded…" toast from Save's own check); test helpers set job via a set_job that clears quiet — cost: none.
Ruling: T7 the one-row top bar decision measures the row's own content widths (last frame's tabs + slot + session bar) instead of fixed 760/940 — phone landscape (915) with RS fonts fits one row and gains ~40 pt of 412 — goes into the final fix wave — cost: a one-frame relayout when the width first crosses the edge.
Ruling: T7 dense-row cut text ends in a sans "…" (RS Plain's "…" glyph is junk) — cost: a mixed-face ellipsis.
Ruling: FR on desktop Swaps, ↑/↓ with a line open moves the selection and the open line together (the pane follows, like a preview) — selected and open never differ — cost: no browsing the list while keeping another line open.
Ruling: FR Swaps Back at Expanded with no editor open clears the selection first, then leaves the screen — same as Bank — cost: one extra Back on desktop.
Ruling: FR phone landscape (915×412, RS fonts) fits one top row with Save only; with Undo + the change count it needs 902 of 899 pt, so the bar drops to two rows on the first edit and returns after Save — accepted for now (no second fix wave) — cost: a layout shift on the first edit in landscape; options for the user: let the account chip shrink below 80 pt, or always reserve room for Undo + count.
Ruling: FR swaps.rs not split (the view reads private LineEditor/NewSwap fields; not mechanical) — a follow-up refactor commit after merge — cost: one large file for now.
