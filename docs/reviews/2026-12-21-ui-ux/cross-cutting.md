# Cross-cutting review: identity, type, colour, spacing, navigation, access, desktop

Scope: every screen, as a system. Evidence: `shots/` (viewed at actual size, then cropped and enlarged where a pixel-level claim is made; crops in `xc-crops/`), source at 7304458 (`crates/bankstander/src`), WCAG 2.x ratios computed from the `theme.rs` hex values. No source edits and no cargo runs.

Limits on the evidence:
- Keyboard, focus, screen-reader and motion behaviour come from source only. Nothing was exercised.
- Some "phone" captures were not rendered as Android. For example, `settings-top-phone-412x915-rs` offers all five Interface size steps, but a real 412 dp phone offers three (`settings-item-list-fonts-menus-busy-phone` shows the real set). Landscape captures show the desktop hint text. So I do not draw touch or copy conclusions from landscape shots.
- The iface125 captures at 360 dp are below what the app offers (`layout.rs:180`, MIN_SCALED_WIDTH). Their truncation ("Test…", "Avan…") is not a defect.

Severity counts: High 0, Medium 3, Low 12.

---

## Measured contrast (text and controls on the fills they are actually drawn on)

| ink | BG | PANEL | BAR | INSET | HOVER_FILL | SELECTED_FILL | PRIMARY_FILL | MENU_FILL |
|---|---|---|---|---|---|---|---|---|
| TEXT | 10.5 | 9.7 | 9.0 | 11.3 | 6.7 | 7.8 | 5.7 | 10.8 |
| LABEL | 8.0 | 7.3 | 6.8 | 8.6 | 5.1 | 5.9 | 4.3 | 8.2 |
| MUTED | 5.3 | 4.9 | **4.53** | 5.7 | 3.4 (not used: `muted_on`) | 4.0 (not used) | 2.9 | 5.5 |
| HEADING | 11.9 | 10.9 | 10.1 | 12.8 | 7.6 | 8.9 | 6.4 | 12.2 |
| GOLD_INK | 8.3 | 7.7 | 7.1 | 9.0 | 5.3 | 6.2 | 4.5 | 8.6 |
| DANGER | 5.4 | 5.0 | 4.6 | 5.8 | (never text) | | | 5.5 |
| WARNING | 9.1 | 8.4 | 7.8 | | | | | on UNSAVED_FILL 6.6 |
| DISABLED_INK | 2.9 | 2.7 | **2.48** | 3.1 | | | | |
| EDGE_CONTROL (non-text) | 3.5 | 3.2 | **2.99** | 3.8 | | | | |
| SLOT_LIGHT (cell outline) | | 1.8 | | | | | | |

How to read it:
- Every text role that carries information passes AA on the fill it is actually drawn on.
- `muted_on` and the "DANGER is never text on hover" rule are real and enforced by unit tests (`theme.rs:525-563`).
- MUTED on BAR (4.53) passes with almost no margin. Nothing important currently uses it there; keep it that way.
- Control edges on the top bar (BAR) are 2.99:1 instead of 3. The difference is negligible because the labels identify the controls.
- The empty bank cell outline is 1.8:1. That is acceptable as a deliberate RS-style bevel: the grid's frame and the item sprites carry the structure.

---

## Findings

### M1. On common Windows scales the RuneScape text is soft, and the Settings note points the user to a fix that does not exist (Medium)
- **Location:** desktop at system scale 125 % or 150 %, which are the Windows defaults on most laptops and on 1080p-at-125 % setups. Also the auto 125 % that `layout::auto_scale` picks on monitors 2200 pt or wider. Captures: `settings-top-desktop-1920x1080-ppp125-rs`, `swaps-list-desktop-1920x1080-ppp125-rs` (crop `xc-crops/s125ppp.png`), `bank-grid-interface-125pct-desktop-2560x1440-rs` (crop `xc-crops/b125.png`). Source: `theme.rs:168-219` (`rs_cap_px` falls back to Noto's cap height when no whole pixel scale is within 15 %), `ui/settings.rs:569-571`.
- **Observed:**
  - At 1.25 and 1.5 px/pt, no whole-pixel size of the RS faces is within 15 % of the role sizes. Every role is drawn at a fractional scale, and the crops show grey fringes on every stem.
  - Settings then shows "RuneScape text is crisp at 100 % and 200 %; Noto Sans is sharper at this size." It shows this while 100 % is already selected and the text is still soft.
  - At native 1.25, neither 100 % (1.25 px/pt) nor 200 % (2.5 px/pt) gives a crisp size.
- **Consequence:**
  - The identity font looks smudged on the desktop setups people are most likely to have.
  - The note sends the user to steps that do not help, so they conclude the font is simply blurry.
- **Correction:**
  - Compute the note from the real crisp steps (`rs_crisp` evaluated for each offered step at the current native ppp).
  - Where there are none, say so plainly: "At your display scaling (125 %) the RuneScape font can't sit on whole pixels; Noto Sans is sharper."
  - Optionally offer an Interface size step that lands on whole pixels. At native 1.25, the step that makes body text crisp is 160 % (2.0 px/pt), so 80 % or 160 % are candidates. Alternatively, size the RS roles to the nearest crisp scale even beyond 15 % when native ppp is fractional.
- **Certainty:** confirmed in render (softness and the note); the step arithmetic is from source.

### M2. The desktop window opens below the desktop layout it was designed for (Medium)
- **Location:** first launch on Windows, Linux or macOS. `lib.rs:152` opens at 1000x720. `layout.rs:9` sets EXPANDED_MIN to 1024. Captures: `bank-grid-legacy-desktop-1000x720-rs`, `swaps-list-folder-session-legacy-desktop-1000x720-noto`.
- **Observed:** the default window is 1000 pt wide, which is the Medium class. At that width the app shows none of the Expanded design:
  - Bank has no inspector. "+ Add items" is a bottom bar that opens a modal, and the embedded Add items list with drag-onto-grid is missing.
  - Ctrl+F on Bank does nothing (`app.rs:1076`, Expanded only).
  - Accounts shows one column.
- **Consequence:** the first impression of the desktop app is the "stretched phone" the overhaul set out to remove (spec, Step 5). The desktop features exist but stay hidden until the user happens to widen the window past 1024. Window persistence keeps the size after that, so many users never see them.
- **Correction:** open at 1280x800, or at least wider than EXPANDED_MIN plus the frame, clamped to the monitor. Keep 360x480 as the minimum.
- **Certainty:** confirmed in render (1000x720 captures) and source.

### M3. On wide desktops the working pairs sit a screen apart, and panes stay empty with a tiny hint (Medium)
- **Location:**
  - Bank, Expanded: `bank-grid-desktop-1920x1080-rs`, `bank-grid-interface-100pct-desktop-2560x1440-rs`, `bank-grid-interface-125pct-desktop-2560x1440-rs`.
  - Swaps: `swaps-list-desktop-1920x1080-rs`.
  - Accounts: `accounts-home-several-desktop-1920x1080-rs`.
- **Observed:**
  - The bank grid keeps its 8 columns at a fixed cell size against the left edge (about 640–800 px wide). The Add items / Bank swaps inspector is pinned to the window's right edge, with 700 px of empty canvas between them at 1920 and about 1100–1350 px at 2560.
  - "drag it onto the grid" therefore means a 1000+ px drag across empty space. Reading a selected item's bank swaps on the right means turning your head away from the item.
  - In Swaps, the 1200 px editor pane holds only "Pick a line, or + New swap" in the smallest muted style, while "+ New swap" sits at the bottom of the left list.
  - Accounts' details pane does the same: "No account open. Tap an account to edit it."
- **Consequence:**
  - Adding many items by drag on desktop is slow and error-prone. Context is lost between the item and its swaps.
  - The screens read as unfinished: large dark voids, with the only text in the void being the faintest role.
- **Correction:**
  - Treat grid plus inspector as one composition capped at a working width (for example, tags, grid and a 340–420 pt inspector placed directly right of the grid), centred or left-aligned as a group.
  - Optionally let bank cells grow up to a cap (RS3's bank scales).
  - For empty detail panes, give the hint body size and LABEL ink near the top of the pane, and put the pane's action there (a "+ New swap" button in the empty Swaps pane).
- **Certainty:** confirmed in render.

### L1. Desktop: the gear has no selected state, and Settings has no title (Low)
- **Location:** `settings-top-desktop-1280x800-rs`, `…-1920x1080-ppp125-rs`. Source: `app.rs:832`, where the gear is a plain `button_named` beside the segmented tabs.
- **Observed:** on Settings no tab is selected and the gear looks exactly as on every other screen. The page starts directly with a collapsible section. The phone's bottom nav does mark the gear (gold top line).
- **Consequence:** there is no "you are here" on the desktop. It is minor, because the user just clicked the gear.
- **Correction:** draw the gear with the selected look (SELECTED_FILL, gold edge, GOLD_INK) while Settings shows, and expose it as selected to AccessKit, as `bottom_nav` does.
- **Certainty:** confirmed in render.

### L2. The type system has two working sizes, and the title role is defined but never used (Low)
- **Location:**
  - `theme.rs:119` and `:394`: TITLE_SIZE 22 and `TextStyle::Heading` are never referenced outside `theme.rs` (grep).
  - Dialog titles (`widgets/dialog.rs:408`), section headers (`nav.rs:315`), "Choose Option" (`menu.rs:330`), tabs and buttons all use `label_style`.
  - Captures: `dialog-save-conflict-desktop-1920x1080-rs` (crop `xc-crops/dlg.png`), `settings-top-*`.
- **Observed:**
  - With the RS faces, label equals body in size (Bold 12 vs Plain 12, both 10-pixel capitals), and only small/meta is smaller (Plain 11). On the desktop every role but meta is 16 pt; on the phone, 48 px em.
  - Hierarchy rests entirely on weight and colour. A dialog title, a section header ("Display"), a tab, and a "Refresh" or "Remove" button are the same face, size and weight. Bank's tag title "farming" is plain body text, no stronger than "46 items".
  - The test `rs_capitals_match_noto_sans_per_role` checks a 25.13 pt desktop title that is never drawn.
- **Consequence:**
  - Long dialogs (save conflict, version prompt, copy settings) read as one even block, so the question does not stand above its explanation.
  - Rows of bold action buttons outweigh the content they act on (L9).
- **Correction:**
  - Use the title role for dialog titles and the bank tag name. On desktop, choose its size so it lands crisp (Bold 12 at 2x = 32 pt), or accept one crisp step up (Bold 12 at k+1, as the phone already does at 64 px).
  - Delete the role instead if a single size is the intent, and drop its test.
- **Certainty:** confirmed in render and source.

### L3. Keyboard focus is hard to see on controls that already have a gold edge (Low)
- **Location:** `widgets/chip.rs:46` draws the focus ring as 2 px GOLD outside. The selected segment (`nav.rs:126-134`) and primary buttons (PRIMARY_EDGE = GOLD) already carry a 1 px gold edge.
- **Observed:** on the selected screen tab, the selected Interface size or Font segment, Save, "+ New swap" and "Keep my edits", focus only thickens an existing gold line from 1 px to 3 px. Focus versus selection on the segmented tabs is the same cue at different widths.
- **Consequence:** a desktop keyboard user tabbing through the top bar cannot easily tell which control will act on Enter.
- **Correction:** make the ring a distinct treatment, for example a 2 px HEADING or white ring with a 2 px gap (offset). It must not share GOLD with selection and primary. Check it against PRIMARY_FILL and SELECTED_FILL (HEADING reaches 6.4:1 and 8.9:1 there).
- **Certainty:** source-derived risk; no focus state was rendered.

### L4. Shortcuts and icon-only buttons are undiscoverable on the desktop (Low)
- **Location:** `app.rs:1033-1078` handles Ctrl+S, Ctrl+Z, Ctrl+Shift+Z, Ctrl+F and Ctrl+1–4. The only on-screen mention of any shortcut is the zoom keys (`ui/settings.rs:542`). There is no `on_hover_text` on Save, Undo, ⚙, ⋯ or ✎ (grep: one tooltip in all of `ui/`, on a chip).
- **Observed:** the spec's `[Save  Ctrl+S]` (overhaul spec, line 243) was not carried out. The icon-only ⚙, ↶, ⋯ and ✎ have good accessible names but no hover tooltip for mouse users.
- **Consequence:** the desktop's fastest paths stay unknown. ↶ (undo) is the least obvious of these icons.
- **Correction:** add desktop-only tooltips: "Save (Ctrl+S)", "Undo (Ctrl+Z)", "Settings", "More for X", "Edit X", and "Accounts (Ctrl+1)" and so on on the tabs. Consider binding Ctrl+, to Settings.
- **Certainty:** source-derived; confirmed absent.

### L5. Touch and mouse words cross platforms (Low)
- **Location:** about 15 strings say "Tap" whatever the platform. Examples:
  - `ui/bank/side.rs:30` "Tap a result to add it, or drag it onto the grid" (desktop inspector)
  - `ui/accounts/mod.rs:191` "Tap an account to edit it" (desktop details pane)
  - `ui/accounts/dialogs.rs:117`, `swaps.rs:961`, `side.rs:310`
  - In the other direction, `ui/ground.rs:110` says "Hold or right-click a name to remove it" on the phone (confirmed in `ground-hidden-items-phone-412x915-rs`).
  - `bank/grid.rs:148` already branches by `finger_sized()`, which shows the intended pattern.
- **Consequence:** small, but it reads as ported rather than made for each platform.
- **Correction:** one helper (`tap_word()` returning "Tap" or "Click", and "hold" or "right-click") used by every hint. Drop "right-click" from phone hints.
- **Certainty:** confirmed in render and source.

### L6. "Choose Option" heads every menu, including menus that are not about game objects, and the ⋯ menus do not name their object (Low; preference with a small comprehension cost)
- **Location:** `widgets/menu.rs:330`. Captures: `accounts-card-menu-desktop-1280x800-rs`, `sessionbar-account-menu-phone-412x915-rs`, `bank-item-menu-phone-412x915-rs`.
- **Observed:**
  - On bank items the RS motif is used well: "Remove *Magic secateurs*" carries the target in GOLD_INK, as the game does.
  - The account card's ⋯ menu reads "Choose Option / Copy settings to accounts / Back up now / … / Delete" with no account named anywhere, and Delete is in it.
  - The account switcher is titled "Choose Option" too.
- **Consequence:** in the card menu, which account Delete applies to is implied only by where the menu is anchored. The RS header on app menus spends the motif where it says nothing.
- **Correction:**
  - Keep "Choose Option" for in-game objects (bank items, tags, swap options).
  - Head the account menus with the account's name ("Test Main · Personal"), or put the target in each row as the bank menu does ("Delete *Test Main*").
- **Certainty:** confirmed in render; the motif choice is a preference.

### L7. The Ellipsis convention is mixed (Low)
- **Location:** `ui/accounts/mod.rs:384-393` has the menu entries "Copy settings to accounts", "Backups" and "Delete", with no "…". The same actions are "Copy settings to accounts…" and "Backups…" as buttons (doc at `:186`). Elsewhere "Delete…", "Edit anyway…", "Open folder…" and "Choose…" do carry it.
- **Consequence:** the cue "this opens a dialog before anything happens" is unreliable. It matters most for "Delete".
- **Correction:** use "…" on every command that opens a dialog, in menus too.
- **Certainty:** source-confirmed.

### L8. Screen gutters and right edges differ between screens (Low)
- **Location:** phone 412 captures.
  - Swaps and Ground content start 12 pt in (`swaps-list-phone-412x915-rs`, `ground-hidden-items-phone-412x915-rs`). Accounts, Settings and the bank tag strip start 8 pt in (`accounts-home-several-phone-412x915-rs`, `settings-top-phone-412x915-rs`, `bank-grid-phone-412x915-rs`).
  - Ground's search field stops where Swaps' "All ▾" button would begin, leaving an unexplained gap on the right. Swaps' search field shares its row with the "All ▾" filter button and ends at the same edge as the cards below.
- **Consequence:** switching tabs makes the page edge jump by 4 pt. The Ground field looks unfinished.
- **Correction:** pick one screen gutter (12 pt reads better with the 48 pt touch rows) and apply it in the screen frame rather than per screen. Let Ground's search fill the row.
- **Certainty:** confirmed in render (measured in px divided by 2.625).

### L9. Repeated bold buttons outweigh the content (Low)
- **Location:** Ground (`ground-hidden-items-phone-412x915-rs`: 97 rows, each with a Bold-12 boxed "Remove"), Settings (three "Refresh" in one panel), and the Backups dialog's boxed timestamps.
- **Observed:** the heaviest ink on the Ground screen is the column of identical "Remove" buttons, not the item names. The hint above them also offers "Hold or right-click a name to remove it", so removal has two routes.
- **Consequence:** the list scans by button instead of by item. It is the "repeated affordance" pattern from the final pass.
- **Correction:**
  - On the phone, use a quieter per-row control: a boxed × with the accessible name "Remove X", or the plain-weight text button style.
  - Name what each "Refresh" refreshes ("Refresh item list", or the row label in the accessible name, which `settings.rs:471` already passes).
  - Keep the hold menu, or drop it from the hint when a row button exists.
- **Certainty:** confirmed in render.

### L10. Disabled Save is fainter than the theme says, in the place it matters most (Low)
- **Location:** `theme.rs:57` describes DISABLED_INK as "about 2.9:1". `widgets/button.rs:74-86` makes the disabled fill transparent. Save sits on BAR, where the ratio is 2.48:1, with a half-strength edge (`accounts-home-several-phone-412x915-rs`, `sessionbar-account-menu-phone-412x915-rs`).
- **Consequence:** WCAG exempts disabled controls, so this is legibility, not conformance. Save is the most important control in the app, and when disabled it should still read as "Save, nothing to save" rather than as a smudge.
- **Correction:** for disabled controls on BAR, give a BG fill (back to 2.9:1) or a slightly lighter disabled ink (about 3:1 on BAR), and correct the comment.
- **Certainty:** computed, and visible in render.

### L11. Screen-reader boundary: no AccessKit on Android, and toasts are not announced on desktop (Low)
- **Location:**
  - `Cargo.toml:23`: AccessKit is desktop-only because cargo-apk cannot package the adapter. TalkBack therefore sees one unlabelled surface on the primary platform.
  - Android's `fontScale` is deliberately ignored (`app.rs:203-208`).
  - On desktop, toasts (`controller/toasts.rs`, `session_bar.rs:254`) set no live-region role (no `set_live` anywhere), so "Saved to the game" and "Not saved: …" are silent to Narrator or NVDA.
  - The collapsible sections expose no expanded state (`nav.rs:303`), unlike `fold_button` (`nav.rs:215`).
- **Consequence:** with the single sighted owner this costs nothing today. It is still an access failure for anyone else, and the failed-save toast is the one message that must be heard.
- **Correction:**
  - Keep the Android limitation written in the README as a known boundary.
  - On desktop, give the toast layer a live region (polite for Ok, assertive for Failed), and set `expanded` on `collapsible`.
- **Certainty:** source-derived.

### L12. No application icon is set (Low)
- **Location:** `lib.rs:148-155`: `ViewportBuilder` has a title and sizes but no `with_icon`.
- **Consequence:** the taskbar, Alt-Tab and window icon fall back to eframe's default or a blank icon. On a desktop beside the RuneScape client it is hard to find.
- **Correction:** ship an original icon (no Jagex art, per `theme.rs:3`) and set it for the viewport. On Android, check the launcher icon in the APK manifest.
- **Certainty:** source-derived; not rendered.

---

## Areas reviewed with no findings
- **Motion:** only the toast fade (0.5 s at the end of a 4 s / 5 s life, `session_bar.rs:254`, `toasts.rs:130`) and spinners. Nothing delays work, and there are no entrance effects. Nothing to change.
- **Busy states:**
  - Settings rows show a spinner, a present-tense label and the row's Refresh disabled (`settings-item-list-fonts-menus-busy-*`).
  - Jobs get a strip above the bottom chrome, plus the label in the dialog that started them (`backups-backups-list-running-*`). Seeing "Backing up…" twice there (dialog and strip) is harmless.
  - Missing sprites show two-letter initials, a stable placeholder that does not shift the layout.
- **360 dp and 110 %:** the phone layouts hold at 360x800 at 100 % and 110 %. The account chip shortens with "…" and keeps its ▾. Bottom nav labels fit. No clipped controls were seen.
- **Landscape phone (915x412):** the one-row top bar takes the screen's action ("+ New swap", "+ Add items") and the session bar. Content keeps the rest.
- **Keyboard model from source:**
  - Escape and Android Back close the innermost layer, and dialogs never confirm on Escape.
  - Shift+F10 opens a focused widget's Choose Option menu (`menu.rs:201`).
  - In Swaps, ↑/↓/Enter/Del work on the list.
  - Ctrl+Z and Ctrl+Shift+Z stay with text fields while typing, and are suppressed under menus and modals.
  - Busy close is held until the job finishes (`app.rs:1022`).

---

## What works well (preserve)
- **The calibration is right for the content.**
  - Warm browns with one gold accent, 1 px borders, 2 px corners and sunken bank cells read as RuneScape without copying Jagex art.
  - The game's own words (options, item names, "Choose Option" on bank items with the target in gold) appear in the game's font. A player recognises "Deposit-All" at a glance.
  - The look serves the content. It is not decoration.
- **Font engineering.** The RS faces are sized by cap height to match each Noto role within 15 %, crisp where a whole pixel scale allows, and the Noto switch keeps the layout stable. On the phone (2.625 px/pt) every role but monospace is crisp, and it shows.
- **Contrast discipline is real and tested.** `muted_on` for hot rows, DANGER never as text on hover or selected fills, and HEADING on primary and danger fills, all enforced by unit tests.
- **Touch:**
  - 48 dp slots for isolated controls and 40 dp bands for wrapped chips and pills, with slots that never overlap.
  - Compact painted shapes inside larger hit slots keep the density without small targets.
- **Accessible names carry their target** ("Edit Battlestaff", "More for Test Main", "Restore from 2026-12-21 …", "Deposit-All, left-click"), with selected and expanded state on segments, pills and fold buttons.
- **Interface size** offers only the steps that fit the screen, defaults to 125 % on wide monitors, and keeps a pick for later.
- **Toasts** stack, keep failures until closed, carry an action and a ×, and float above the bottom chrome.
- **The phone navigation model** (session bar on top, screen action above the bottom nav, bottom nav with the gear) is clear and consistent across the four screens.

---

## Top 5 recommendations
1. Fix the RS-font softness message at fractional desktop scales: state the truth at 125 % and 150 %, and offer a crisp step or Noto (M1).
2. Open the desktop window wider than the Expanded threshold, at 1280x800 clamped to the monitor (M2).
3. Keep the bank grid and its inspector together at a working width on wide desktops, and put useful text and the action in empty detail panes (M3).
4. Give focus its own ring colour, distinct from gold selection and primary edges, and add desktop tooltips that show Save, Undo and tab shortcuts (L3, L4).
5. One copy pass across platforms: Tap/Click and hold/right-click by platform, "…" on every dialog-opening command, and menus that name their object (L5, L6, L7).
