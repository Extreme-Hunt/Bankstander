# Swaps and Ground: UI/UX review

Scope: the Swaps view (list, search, filter chips, the line editor, hide/remove, "+ New swap", Shift-click swaps, empty and zero-result states) and the Ground items view (list, search, add dialog, remove, long lists).
Evidence: the catalogue shots (`swaps-*`, `ground-*`, phone 412x915 / 360x800 at 100 and 125 %, landscape 915x412, desktop 1280x800 and 1920x1080, rs font unless noted). Source: `crates/bankstander/src/ui/swaps.rs`, `swaps_state.rs`, `ui/widgets/chip.rs`, `ui/ground.rs`, `ground_state.rs`, `add_dialog.rs`; fixtures `swaps_u0.dat` and `prefs_u0.dat`.
Not exercised: real-device touch (hold, drag, IME Enter), TalkBack, and what the game does with each kind of line. Those claims are marked as source-derived.

Severity counts: High 0, Medium 8, Low 9.

---

## Medium

### SG-1. In the line editor, nothing says what × does in the game, and it reads like "take out of the menu"
- **Location:** the line editor on all sizes (`swaps-item-editor-battlestaff-phone-412x915-rs.png`, `swaps-line-editor-open-desktop-1920x1080-rs.png`). Source: `swaps.rs:1621-1626` (the only note is "The first is the left-click."), `swaps.rs:1134` ("Available"), `chip.rs:178` ("Remove {text}"), `swaps_state.rs:523` (toast `Removed "…"`).
- **Observed:** each row has an eye (hide, the `-`) and a ×. Only the New swap form explains what × means in the game: "options you remove keep the game's order after these" (`swaps.rs:963`). The line editor has no such note. A removed option drops into "Available", the toast says `Removed "Deposit-5"`, and the accessible name says "Remove Deposit-5". All three suggest it is gone from the game's menu.
- **Consequence:** two controls side by side look like "hide" and "delete", but in the game they mean "hide" and "stop reordering (it falls back to the game's order, below the listed ones)". A player who taps × on "Drop" so that it "won't be there" still sees Drop in the game. The decision "options moved to the bottom are shown as such" is not visible in the editor: unlisted options are presented as merely "Available".
- **Correction:** carry the New swap sentence into the line editor under the rows (for example "Options not listed here keep the game's order, after these."). Rename "Available" to something like "Not listed (game's order)". Word the × name and toast as "Unlist" or "Back to the game's order" rather than "Remove". Keep the eye exactly as it is.
- **Certainty:** source-derived (from the app's own New swap hint). Game behaviour is not observed.

### SG-2. A line with both deposit and withdraw options shows a left-click that its labelled menu doesn't have
- **Location:** Bird nest in `swaps-filter-withdraw-phone-412x915-rs.png` and `swaps-list-desktop-1280x800-rs.png`. Source: `swaps_state.rs:115-124` (any Withdraw-* makes the line "Bank · Withdraw"), `swaps.rs:150-158` (left-click = first non-hidden option, whatever it is). Real data: `swaps_u0.dat` has `Bird nest,Deposit-All,…,Deposit-1,Withdraw-14,Withdraw-All,…`.
- **Observed:** the card is labelled "Bank · Withdraw", but the gold left-click bar sits on **Deposit-All**, an option the withdraw menu doesn't have. The line appears under the Withdraw filter only, never under Deposit.
- **Consequence:** the screen makes a wrong claim about what a left-click does in the bank. Its deposit order can't be found through the Deposit filter. This is the user's own file, so it is not a theoretical case.
- **Correction:** for a bank line, mark as left-click the first non-hidden option that belongs to the labelled menu. Give a mixed line both filters (or a "Bank · Deposit + Withdraw" label) and a note in its editor ("This line has deposit and withdraw options; the game uses …"). Don't split or rewrite it automatically.
- **Certainty:** the wrong marker is confirmed in render. How the game applies a mixed line is not verified.

### SG-3. A search or filter with no results, and an empty file, are a blank page with a small count
- **Location:** `swaps-search-no-results-phone-412x915-rs.png` (and desktop). Source: `swaps.rs:788-790`, `swaps.rs:651-653`, with no message in `chips`/`dense` when `visible` is empty.
- **Observed:** "zzzz" leaves only "0 of 150 lines" in small muted text above about 1,500 px of empty space. A category filter plus a search gives the same result, with no word about which of the two emptied the list. A file with no lines shows nothing at all, because the count only appears while a filter is active. Ground does better: "No hidden name matches." / "Nothing is hidden yet." (`ground.rs:113`).
- **Consequence:** it is unclear whether the account has no swaps, whether the filter hides them, or whether the name is simply not swapped yet. On the phone, the commonest next step (make a swap for the name just searched) is not offered.
- **Correction:** in the list area, write "No lines match "zzzz"" (adding "in Withdraw" when a filter is set), with "Clear search" / "Show all" and "+ New swap for "zzzz"" that opens the add dialog with the query filled in. For an empty file: "No swaps yet."
- **Certainty:** confirmed in render (search). The empty file is source-derived.

### SG-4. "+ New swap" suggests only items, although it asks for "an item, NPC or object"
- **Location:** the New swap add dialog (`swaps-new-swap-dialog-ranarr-fitcheck-phone-412x915-rs.png`). Source: `swaps.rs:1041` (hint), `swaps_state.rs:310-331` (`name_suggestions`: the file's names, then `db.search`, the item list only).
- **Observed:** the game's NPC and object names (already loaded in `MenuIndex`, see `npc_object_menu`) are never suggested. For an NPC or object the file doesn't already have, the only path is the free-text "Use "…"" row. Its name is not checked, and the form only falls back to "Tap options in the order you want" when the menus don't know it (`swaps.rs:960-961`).
- **Consequence:** a typo or a wrong case in an NPC or object name ("Bankers", "bank booth") silently makes a line the game never matches. The player only finds out in game.
- **Correction:** add NPC and object names from the menu index to the suggestions, tagged "NPC" or "Object". When the picked name isn't known to any menu, show a warning line in the form ("Not a known item, NPC or object: check the spelling").
- **Certainty:** source-derived.

### SG-5. Shift-click swaps: when entryswapsalt.dat is missing, there is no way to start
- **Location:** the Shift-click swaps tab, when the account has no `entryswapsalt.dat`. Source: `swaps.rs:314-316` → `problem()` (`swaps.rs:390-394`): the tabs and "entryswapsalt.dat is missing.", with no action bar. `Session` keeps it `Parsed::Missing` (`session.rs:303`).
- **Observed:** the tab shows a file name and nothing to do. "+ New swap" is not drawn.
- **Consequence:** an account that has never saved a shift-click swap can't get its first one from this app. The message is in file-system words, not player words.
- **Correction:** if writing a new file is safe (the header is a known version), offer "+ New swap" and create the file on Save. Otherwise say why in player terms ("This account has no shift-click swaps yet. Set one in the game first, then come back.").
- **Certainty:** source-derived, not rendered. Whether the game always writes the file is unverified.

### SG-6. "Hide "ranarr"" leads the add dialog, but the game hides by exact name
- **Location:** `ground-add-dialog-ranarr-fitcheck-phone-412x915-rs.png`. Source: `ground.rs:5-6` ("The game matches these by name (wildcards such as `*` included)"), `ground.rs:175-178`, `ground_state.rs:12-16`.
- **Observed:** a partial query offers `Hide "ranarr"` as the first and most prominent row, above the four real item names. Tapping it hides at once (the dialog stays open, with no toast for an add). The wildcard is mentioned only in the hint, which disappears once typing starts.
- **Consequence:** a likely mis-tap adds a name that matches no item, so nothing is hidden in game. The player probably meant "Ranarr weed", or all ranarr items (`*ranarr*`). Duplicates are case-sensitive (`gold ring` beside `Gold ring` is accepted, `ground_state.rs:12`), so near-duplicates also pile up.
- **Correction:** when the typed text matches no item exactly, put the item matches first and phrase the free row as `Hide exactly "ranarr"`. Add a `Hide all containing "ranarr" (*ranarr*)` row. Compare names without case for the ✓ and for the duplicate refusal.
- **Certainty:** the row order is confirmed in render. The game's matching is source-derived, from the module's own documentation.

### SG-7. Ground's long list is in file order, and on the desktop it reads across three columns
- **Location:** `ground-hidden-items-phone-412x915-rs.png` (97 names: Gold ring, Bucket, Spade, Logs, then seeds…) and `ground-hidden-items-desktop-1920x1080-rs.png`. Source: `ground.rs:103-104`, `ground.rs:119-138` (row-major cells), `ground_state.rs:22` (an add appends).
- **Observed:** names appear in insertion order. At Expanded they fill rows left to right across three columns, so neighbours in a column are unrelated. A name just added lands at the very end, out of view.
- **Consequence:** scanning or checking "is X hidden?" without the search is slow, and on the desktop hard to follow. After the add dialog closes there is no visible confirmation in the list.
- **Correction:** show the names sorted A-Z (display only; the file order is unchanged), and fill columns top to bottom at Expanded. After adds, scroll to or briefly highlight the new names. The search, which already works, stays the main route.
- **Certainty:** confirmed in render.

### SG-8. On the phone, every option is a touch-sized chip, so the list runs to about 19 screens for 150 lines
- **Location:** `swaps-list-phone-412x915-rs.png`, `swaps-filter-withdraw-phone-412x915-rs.png`, landscape `swaps-list-phone-landscape-915x412-rs.png`. Source: `swaps.rs:1503-1543`, `chip.rs:60-66` (each chip in a `row_touch` slot).
- **Observed:** a bank line takes 2-3 rows of 48 dp chips, so about 8 cards fit on a screen and 150 lines need about 19 screenfuls. A tap on any chip only opens the editor. Reordering inside the list needs a hold and drag that the editor also offers. In landscape the cards stretch to 915 dp, with the ✎ about 800 dp from the name and only 3 cards visible.
- **Consequence:** browsing or checking several lines costs a lot of scrolling, with no gain in precision, because the chips' own targets mostly duplicate "open the editor".
- **Correction (preference, with rationale):** on Compact, show each card's options as one wrapped text line in the game face, as the desktop dense row does (gold left-click, struck-through hidden, "…" when cut). Make the whole card the tap target and keep reordering in the editor page. If drag in the list must stay, at least cap the chip height at the visual size and let the card, not each chip, carry the 48 dp target. In landscape, cap the card width or use two columns.
- **Certainty:** the density is confirmed in render. The proposed form is a preference.

---

## Low

### SG-9. Search covers names only, and its placeholder doesn't say so
`swaps_state.rs:392-400` matches `l.name` only. Searching "Teleport" or "Deposit-All" returns 0. **Correction:** either match options too (with the line's matching chip highlighted), or say "Search names". Source-derived.

### SG-10. At narrow sizes the context outranks the name
`swaps-item-editor-iface125-phone-360x800-rs.png`: the page head shows "Battle…" in full view of "Bank · Deposit" (`swaps.rs:486-495`: the context is measured first and the name gets what is left). The name is the identity. **Correction:** truncate or drop the context before the name, or put the context on a second line under it. Confirmed in render.

### SG-11. New swap on the phone is an inline panel, but editing is a full page
`swaps-new-swap-guided-add-ardougne-cloak-phone-412x915-rs.png`: the form sits above the list, which still scrolls behind it, with "Close" as a plain button before the name and "Add swap" at the bottom left. A line edit, by contrast, is a page with ← and a full-width Done (`swaps.rs:550-554` vs `472-516`). **Correction:** on Compact, open New swap as the same kind of page (← "New swap", "Add swap" in the action bar). Confirmed in render.

### SG-12. "Add swap" is greyed out without a reason in some cases
`swaps.rs:974`: a name containing "," disables Add with no note (only unencodable characters get one). "Already has a withdraw swap: edit it in the list" (`swaps.rs:951`) names the fix but gives no link to the line. **Correction:** add a comma note; make "edit it" open that line. Source-derived.

### SG-13. "Done" in the New swap name dialog means "cancel"
In the swaps add dialog a tapped row picks and closes (`swaps.rs:1029-1035`), so "Done" (`add_dialog.rs:271`) only ever closes without a pick. It is styled as the primary button. In Ground the same dialog adds several names, where "Done" is right. **Correction:** label it "Cancel" (secondary) in Swaps. Confirmed in render plus source.

### SG-14. A dragged hidden option shows its raw "-"
`swaps.rs:1735-1737` and `swaps.rs:1165-1167` pass the stored text ("-Talk-to") to `drag_label`, while chips and rows strip the dash. **Correction:** strip the prefix (and strike it through) in the drag label. Source-derived.

### SG-15. The drop target is a whole highlighted row, and the drag label covers its name
`swaps-option-drag-in-progress-desktop-1280x800-rs.png`: the label centred on the pointer hides "Deposit-14", the row it will land on. Whether the option goes before or after it depends on the direction of travel. **Correction:** offset the label above and left of the pointer or finger, and draw an insertion line instead of filling the target row. Confirmed in render.

### SG-16. Ground's 97 bold "Remove" buttons outweigh the names, and the hint repeats them
Phone and desktop shots: each row carries a bordered button in the RS bold face, heavier than the plain names. On the desktop the buttons sit at ragged x positions. The line "Hold or right-click a name to remove it." repeats an action already visible on every row (`ground.rs:110`). **Correction:** a muted × at a fixed right edge (as in the swaps editor), with the accessible name "Remove {name}" kept. Drop the "Hold or right-click" sentence and keep the count. Confirmed in render.

### SG-17. The "+ custom" field has no keyboard submit
`swaps.rs:1146-1162`: the field and its "Add" button. Nothing in the code adds on Enter or the IME action, so on the phone the player has to close the keyboard or reach for Add. **Correction:** add on Enter when `ok`. Source-derived; real-device IME not tested.

---

## What works and should stay

- **The line editor page on the phone.** Framed rows with ≡, eye and × at 48 dp, a gold left-click bar plus the "The first is the left-click." / "The first shown option is the left-click." note, and Move up / Move down / Make left-click in the handle's menu as a non-drag path.
- **One vocabulary.** Item · Worn · Withdraw · Deposit · Buy · Sell · NPC/object in the filters, the New swap tabs and the context labels. The folded filter button reads the current filter ("Withdraw ▾"), and picking one folds it again on the phone.
- **Hidden options.** Struck through with a dashed edge in chips, dense rows and editor rows, with "All options are hidden." for an all-hidden line, consistent with "−" meaning hide.
- **Undo instead of confirms.** Toasts name what was removed, hidden or moved. Removing the last option deletes the line, with Undo.
- **New swap preselects the game's own menu in order** and refuses a second withdraw or deposit line with a stated reason.
- **The desktop dense list.** Sprite, name, options in the game face, context at the right, a tooltip for cut text, ↑/↓/Enter/Delete, and the editor beside the list.
- **Ground.** Its empty and no-match messages, aligned sprite slots, the multi-add dialog that marks names already hidden with ✓, and the count "N of M hidden names".

## Top 5 recommendations

1. **Explain × in the line editor** (SG-1): unlisted options keep the game's order below the listed ones. Rename "Available" and the "Remove" wording to match.
2. **Fix the left-click marker and filtering for mixed bank lines** such as Bird nest (SG-2).
3. **Give Swaps real empty and no-match states**, with Clear and "+ New swap for "query"" (SG-3).
4. **Make names safe to add:** NPC and object suggestions with an unknown-name warning in New swap (SG-4), and an exact-or-wildcard choice in Ground's add dialog (SG-6).
5. **Make the long lists faster to scan:** compact option text on phone cards (SG-8), and A-Z, column-major Ground names with the new name revealed after an add (SG-7).
