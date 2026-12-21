# UX review: accounts area

Scope: Accounts home (cards, empty / no-root / no-PC-client states), Expanded account details, card ⋯ menu, Copy settings (incl. from a phone/PC copy), Backups list / Back up now / Restore / Delete, session bar and account dropdown, change sheet and Discard, Save / draft / version / save-conflict prompts, Settings (every section), first start offer, toasts.

Evidence: the catalogue's PNGs, each opened at actual size (phone 412x915 and 360x800 at 100/110/125 %, landscape 915x412, desktop 1280x800 and 1920x1080, rs and noto), plus source at 7304458 (`ui/accounts/{mod,dialogs}.rs`, `ui/session_bar.rs`, `ui/settings.rs`, `controller/{mod,ops,prompts,toasts,save}.rs`, `app.rs`). Nothing was run or edited.

What was not observed: keyboard focus order and visible focus, TalkBack / AccessKit output, real Android insets and soft keyboard, native folder dialogs, the job strip on its own, the restore confirm with unsaved edits, the Keep backups **Custom** state with its number field, and the retention confirm ("Keep only the last N backups?"). Fixture artefacts that are not findings: the temp-folder path in the chip on the empty, no-root and no-PC-client shots, and the `Ra` / `?` items.

Severity counts: High 0, Medium 6, Low 13.

---

## Medium

### ACC-M1: The account chip cuts the profile off first, so at phone widths Personal and Work can't be told apart
- **Where:** session bar on every screen, phone 360x800 at 110 % (`sessionbar-change-sheet-iface110-phone-360x800-rs`: "Test Main · Pers…") and 288 pt / 125 % ("Test…"). With Undo also showing (any time after an edit), the room shrinks by one more 44 dp slot. Source: `ui/session_bar.rs:106-131` (`account_chip` cuts the end of `account`), label built by `controller/mod.rs:621-631`.
- **Observed:** the chip is the account name plus " · Personal/Work", cut at the end with "…". The first thing lost is the profile, then the end of the name. The same game account can be logged in on both profiles (u0 and u10 with the same id), and then the two labels differ only in the part that gets cut.
- **Consequence:** the bar's one job is to say which account Save writes to. On a 360-dp phone mid-edit it can't, and Save, Undo and Discard all act on the account the chip names.
- **Correction:** shorten the name, not the profile. Keep the place as a fixed suffix outside the cut (e.g. "Test Ma… · Work", or a short P/W badge after the name) and truncate only the name. If a middle cut is used, keep the name's distinguishing tail.
- **Certainty:** confirmed in render (110 % and 125 % at 360 dp). The two-profile same-name case comes from the source and README.

### ACC-M2: An open snapshot or folder session carries the live account's label, but nothing else marks it as open
- **Where:** Accounts at any size. `accounts-home-several-*` (phone and 1920) and `accounts-home-open-account-phone-360x800-rs` show the chip "Test Main · Personal" (with "• 1 change") while no card has the gold "editing" edge and the Expanded details say "No account open. Tap an account to edit it." Source: `controller/mod.rs:621-631` (`describe` names a `Folder` session that `is_current_of` an account by that account's label), `controller/ops.rs:191-202` (`live_for` is false for it), `ui/accounts/mod.rs:190-192, 294, 302`.
- **Observed:** the bar shows the session as "Test Main · Personal", the same text as the live game folder. The cards and details treat it as nothing open, and tapping Test Main's card asks the "has unsaved edits / Discard and open" question about what looks like the same account. A save there toasts "Saved" rather than "Saved to the game" (`controller/toasts.rs` `save_toast`), the only clue.
- **Consequence:** the user can edit and save the hidden `current/` snapshot (opened with Open folder…, or reopened from an old draft) believing it is the game. The settings then don't reach the game, and the card/bar contradiction is confusing.
- **Correction:** name non-live sessions differently in the chip ("Test Main · Personal (copy)" or "snapshot"). Mark the matching card ("copy open" in muted ink rather than gold "editing"). Make the details pane say what is open instead of "No account open". Keep "Saved" vs "Saved to the game" as is.
- **Certainty:** confirmed in render (the fixture session is exactly this state) and in source.

### ACC-M3: Backups list rows are bare second-precision timestamps; nothing says what made each one or what restoring it changes
- **Where:** Backups dialog, phone and desktop (`backups-backups-list-*`, `backups-restore-*`). Source: `ui/accounts/dialogs.rs:70-151` (row button text is `r.time`, line 130), `controller/prompts.rs:200, 314-322`.
- **Observed:** each set is a button reading "2026-12-21 21:23:51" with its file sizes under it. Two sets two seconds apart look the same. There is no hint of which action made a set (Save, Copy, Restore, Back up now) or which files differ from the game now. The card says "Last backup 21:23" and the toast "same as 21:23", neither of which matches the list's format. The button text doesn't say it restores; that rests on the muted line "Tap a time to put those files back into the game."
- **Consequence:** picking the right set to undo a bad save or copy is guesswork. The confirm dialog and the backup taken before a restore make a wrong pick recoverable, but each one costs a round trip.
- **Correction:** keep the set model and show the time the way the rest of the app does ("Today 21:23:51", "21 Dec 21:23"). Add a short origin tag when the run that made the set is known (the Results log already pairs runs with their backups), or at least mark files whose bytes equal the game's current ones as "same as now". Make the time visibly a restore target ("Restore…" on the row, or a row-wide tap with a chevron).
- **Certainty:** confirmed in render. The origin data isn't stored with the set today (`BackupRow` has only time and files), so the origin tag needs a small record or a match against Results.

### ACC-M4: The "• n changes" sheet shows counts only and offers only Discard, then asks again with file names
- **Where:** change sheet (`sessionbar-change-sheet-*`), then `dialog-discard-confirm-*`. Source: `ui/session_bar.rs:196-206`, `app.rs:782-801`, `controller/save.rs:221`, `controller/prompts.rs:463`.
- **Observed:** tapping the pill opens "Unsaved changes / Swaps: 1" with a red Discard first and Cancel. There is no Save, and the counts can't be tapped to go to that screen. Discard then opens a second dialog, "Discard unsaved changes to Test Main · Personal? / entryswaps.dat": the same thing, now named by file instead of by area.
- **Consequence:** the one control that promises "see my changes" mostly leads to throwing them away. A user who wants to check before saving has to close it and hunt. Discard costs two confirmations that use different words for the same thing.
- **Correction:** make each area line a link to its screen. Add Save (primary) beside Discard (red) and Cancel. Since Discard is already a deliberate second step from the pill, either drop the extra confirm or keep it and word it with the same area labels ("Discard 1 change to Swaps?").
- **Certainty:** confirmed in render and source.

### ACC-M5: On the desktop, setup that other screens depend on sits at the bottom of Settings, below a growing log
- **Where:** Settings at Expanded (`settings-game-folder-*-desktop-*`, `settings-keep-backups-desktop-*`). Accounts' no-PC-client state (`accounts-no-pc-client-*`). Source: `ui/settings.rs:121-143` (order: items, Display, Keep backups, Results (up to `LOG_LEN` = 12 runs, `controller/mod.rs:62`), Game folder, Backups folder), `ui/settings.rs:156-161`, `ui/accounts/mod.rs:57, 251-254`, `app.rs:716-718`.
- **Observed:** the order is Item list/fonts/menus, Display, Keep backups ("Choose the Backups folder first: the setting is kept there."), Results (each run several lines of full paths), Game folder ("Auto: no game folder found", red), Backups folder ("not chosen", red). Accounts' "Open Settings" only switches screen; it doesn't bring Game folder into view. Keep backups points to a section further down.
- **Consequence:** on a first desktop start, the two prerequisites for having any accounts and backups at all are the last things on the page. After a few runs they sit below a long log, and the button meant to take the user there lands at the top.
- **Correction:** put the two folder panels first on the desktop (they are setup, not preferences), or right after Display. Move Results last. Have "Open Settings" from Accounts scroll Game folder into view (Results already has a `scroll_to_me` path).
- **Certainty:** order and copy confirmed in render. Where "Open Settings" lands is from source (no scroll request).

### ACC-M6: Files, areas, "changes" and "edits" are mixed in the same flows
- **Where:** change sheet ("Swaps: 1") vs Discard confirm ("entryswaps.dat"). Switch-account dialog (title "has unsaved edits", body "Unsaved changes in … : entryswaps.dat"). Draft prompt ("Unsaved: preferences2.dat"). Card status ("Missing entryswapsalt.dat"). Copy confirm's folded "Files" (`… -> …: preferences2.dat`) vs Copy dialog's ticks ("Bank tags, ground items and client settings"). Source: `controller/ops.rs:16-20`, `controller/prompts.rs:447-450, 463`, `ui/accounts/dialogs.rs:319-320`, `ui/accounts/mod.rs:412-413`, `ui/accounts/dialogs.rs:24-30`.
- **Observed:** the same unsaved state is called by area in one dialog and by file name in the next. "preferences2.dat" stands for bank tags, ground items and client settings but is never explained outside the Copy dialog's tick labels.
- **Consequence:** at decision points (restore a draft? discard? switch?) the user has to translate file names back into what they edited. The owner knows the files, but `preferences2.dat` hides which of three things is affected.
- **Correction:** use the area labels the sheet already uses (Swaps, Shift-click swaps, Bank tags, Ground items) in every question about unsaved edits, with the file name at most in muted ink or in the folded detail. Pick "changes" or "edits" and use it throughout.
- **Certainty:** confirmed in render and source. Preference element: which word to keep.

---

## Low

### ACC-L1: The Expanded details pane adds little and says "Tap" on a desktop
- **Where:** Accounts at 1280/1536/1920 (`accounts-open-account-details-1change-desktop-*`, `accounts-home-several-desktop-1920x1080-rs`). `ui/accounts/mod.rs:189-225`.
- **Observed:** the right column holds the short name, the place, "Swaps: 1" and two buttons that are also in ⋯. At 1920 it is a few small lines in an otherwise empty half-screen. With nothing open: "No account open. Tap an account to edit it."
- **Consequence:** the width that "larger on big screens" earns goes unused. The Backups list, the area's main desktop task, opens as a modal dialog while this pane sits empty.
- **Correction:** show the open account's Backups list inline here (Back up now, the sets, Restore), with the change counts linking to their screens. Say "Click" or "Choose an account" on the desktop.
- **Certainty:** confirmed in render. Suggested content is a preference with rationale.

### ACC-L2: Six different date/time formats in one area
- **Where:** card "Last backup 5 Dec" / "21:23". Backups list "2026-12-21 21:23:51". Delete dialog "1 backup, 2026-12-05 11:00:00 … 2026-12-05 11:00:00". Draft prompt "2026-12-21 21:29". Copy-from-copy "11 Dec 2026, 15:40". Results "22:45:05". `ui/accounts/mod.rs:66-71`, `ui/accounts/dialogs.rs:318`, `controller/prompts.rs:317`.
- **Consequence:** matching a card's "21:23" to a list row, or a draft to a backup, takes reading effort. A one-backup range repeats the same time twice.
- **Correction:** use one short form (`short_when`: time today, else "21 Dec 21:23", year only when not this year) everywhere. Add seconds only where two sets fall in the same minute. Print a single time for a one-set range.
- **Certainty:** confirmed in render.

### ACC-L3: The Copy confirm's file list repeats the source on every line
- **Where:** `copy-settings-confirm-*` (9 lines for 3 targets × 3 files, each "Test Main · Personal -> Wwww… · Personal: entryswaps.dat"). `controller/prompts.rs:450`.
- **Consequence:** on a phone the long names wrap every line, and the list is hard to scan for which target gets what.
- **Correction:** group by target: a target heading, then its file names (in area words, see M6). The source is already in the title.
- **Certainty:** confirmed in render.

### ACC-L4: "Missing entryswapsalt.dat" on most cards reads as a fault for a normal state
- **Where:** cards (`accounts-home-several-*`). `ui/accounts/mod.rs:412-413`.
- **Observed:** an account that never set a shift-click swap has no `entryswapsalt.dat`. Three of four cards carry the line, in the same muted style as real problems.
- **Consequence:** noise on the home screen, and a reason to doubt a healthy account.
- **Correction:** say nothing for a missing `entryswapsalt.dat` (or "No shift-click swaps"). Keep "Missing" for files the game always writes.
- **Certainty:** source-derived (that a missing alt file is normal comes from the game's behaviour). Confirmed in render.

### ACC-L5: "Not read yet: Refresh reads it." points at an ambiguous button
- **Where:** Settings › Keep backups (`settings-keep-backups-*`). `ui/settings.rs:160`.
- **Consequence:** Settings has three Refresh buttons (item list, fonts, menus), none of which reads the setting. The right one is on Accounts.
- **Correction:** "Not read yet: Refresh on Accounts reads it." (as Game folder already says), or a Refresh button in this panel.
- **Certainty:** confirmed in render and source.

### ACC-L6: Copy dialog's Next is disabled with no reason given
- **Where:** `copy-settings-dialog-*` (nothing ticked under To:, Next dimmed). `ui/accounts/dialogs.rs:38-39`.
- **Correction:** a muted line under To: while none is ticked ("Tick at least one account."), or keep Next enabled and say so on press.
- **Certainty:** confirmed in render.

### ACC-L7: The herb-label checkboxes have no heading
- **Where:** Settings › Display, phone and desktop (`settings-display-section-*`). The muted sentence "Labels on item slots for herbs…" sits directly under Interface size, then four checkboxes, then "Label length".
- **Consequence:** the sentence reads as a note on Interface size. The four ticks and Label length don't read as one group.
- **Correction:** a "Item labels" sub-heading like "Font" and "Interface size", with the sentence under it and Label length inside the same group.
- **Certainty:** confirmed in render.

### ACC-L8: The Menus row says "Refresh menus builds them", but its button just says Refresh
- **Where:** Settings › Item list, fonts and menus (`settings-top-*`).
- **Correction:** label the button "Build" while the menus have never been built, as the start-up offer does. Keep "Refresh" / "Update" afterwards.
- **Certainty:** confirmed in render.

### ACC-L9: The no-root state offers both "Check again" and "Refresh"
- **Where:** `accounts-no-root-*`. `ui/accounts/mod.rs:162-180`.
- **Consequence:** two buttons with no visible difference. Refresh can't find accounts without root.
- **Correction:** hide Refresh while `no_root`, or make it the same action.
- **Certainty:** confirmed in render. Whether Refresh also re-checks root wasn't traced.

### ACC-L10: The chip's ⏷ arrow shows when nothing is open, but tapping it navigates instead of opening a menu
- **Where:** "No account open ⏷" (`backups-*`, `toast-ok-removed-from-list-*`). `ui/session_bar.rs:162-167`.
- **Correction:** drop the arrow when `!open`, or open the same account menu listing the openable accounts (which also saves a trip to Accounts).
- **Certainty:** confirmed in render and source.

### ACC-L11: The same refusal is worded three ways with different actions
- **Where:** Save toast "Not saved: the game is running" [Retry] (Force close only on the phone). Delete toast "Refused: The game is running; close it first" [Force close][Details]. Results button "Force close game". Copy "Close the game first". `controller/toasts.rs:163-251`, `ui/settings.rs:234`.
- **Correction:** one pattern: "Not <verb>: the game is running" with Force close (phone) and, where retrying makes sense, Retry. One button label, "Force close game".
- **Certainty:** confirmed in render.

### ACC-L12: The Keep backups number may flag an error while it's still being typed
- **Where:** Settings › Keep backups › Custom. `ui/settings.rs:168-174` shows "Keep at least 5 backups." whenever the field parses below 5, so typing "10" shows the error after "1".
- **Correction:** validate on Apply or on losing focus, or only once the value has been below 5 for a moment. Apply is already disabled while invalid.
- **Certainty:** source-derived. The Custom state wasn't rendered.

### ACC-L13: At 1920x1080, 100 %, the muted helper text in Settings and the Accounts details is about 9-10 px tall
- **Where:** `settings-keep-backups-desktop-1920x1080-rs`, `accounts-home-several-desktop-1920x1080-rs`.
- **Note:** a cost of the decided default (100 % below 2200 pt), not a re-litigation. The helper and explanation lines (hold-delay notes, KEEP_NOTE, "No account open…") are the hardest text to read at that size, while the Interface size control that fixes it sits mid-page. Consider giving muted helper text a floor one step above `small` on Expanded.
- **Certainty:** confirmed in render (pixel estimate).

---

## Works well, keep

- The Delete dialog lists every folder and file it will delete. It needs a tick ("I understand this can't be undone"), keeps Cancel as the focused default and says when files on the other side are untouched.
- Remove from list is immediate, with an Undo toast and a folded "Removed accounts (n)" holding Bring back and Delete….
- The Save-conflict and draft-merge questions name exactly what both sides changed ("bank tag "mine" (the game's: "From the game")") and what each answer does. Primary, red and neutral roles are correct.
- The unknown-version prompt states the scope ("every account's … in version 2 … now and later"). Its read-only strip under the bar has Edit anyway….
- The switch-account dialog names the target and the consequence ("Opening Test Alt · Work discards them unless you save first"), with Save first / Discard and open / Cancel. The Copy confirm offers Save and copy / Copy without them.
- The Backups list stays open on Back up now and reports inline ("Already backed up (same as 21:23)"). Restore has per-file ticks and "The game's current files are backed up first."
- Toasts: Failed ones stay until closed, Ok ones fade. They pause and hide while a dialog is open. Every one has its own × and at most three are kept, evicting Ok before Failed. Save's toast carries the backup time and a Restore.
- The open card's gold edge, "editing" and the same "• n changes" pill as the bar. A long name truncates while the profile label stays.
- The no-root note says why and what to do (Magisk/KernelSU, allow in the root manager) and has Check again.
- Hold-delay settings: one number field, a plain-language explanation, "0 = drag at once; swipe on empty space to scroll", Reset to default disabled at the default.
- The game-style "Choose Option" menus with Cancel, and the red Delete last in ⋯.

---

## Top 5 recommendations

1. Keep the profile (Personal/Work) visible in the account chip at every width and truncate only the name (M1).
2. Give non-live snapshot/folder sessions their own label and card marker so the chip never claims the live account when the game isn't what's open (M2).
3. Make Backups rows identifiable: the app's short date format, a "same as now" mark per file and, where known, the run that made the set. Make each row read as a restore target (M3, L2).
4. Turn the changes sheet into a review: area lines that go to their screen, Save beside Discard, one Discard confirmation in the same words (M4), and area names instead of file names in every unsaved-edits question (M6).
5. On the desktop, put Game folder and Backups folder at the top of Settings and have Accounts' "Open Settings" scroll there. Move Results last (M5), and fix the "Refresh reads it" pointer (L5).
