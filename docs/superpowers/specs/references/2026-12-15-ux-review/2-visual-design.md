# bankstander: visual design and consistency review

Lens: visual hierarchy, typography, colour, components, iconography. Read-only review of the
44 screenshots in `shots/` (phone, phone-landscape, laptop, desktop) and of
`crates/bankstander/src/ui/theme.rs`, `ui/widgets.rs`, `ui/sync/mod.rs`, `ui/sync/dialogs.rs`,
`ui/bank/*`, `ui/swaps.rs`, `ui/ground.rs`, `ui/picker.rs`, `app.rs`.

**Font caveat.** The screenshots were rendered with the fallback chain (`RsFonts::default()`):
titles and labels in **Pixelify Sans**, body text in egui's default sans (Ubuntu-Light). On a
device where "Refresh fonts" has built the RuneScape faces, body and small text become RS
Plain 12/11, labels and buttons RS Bold 12, titles Quill 8 (`theme.rs:133-138`). So the real app
is *even more* pixel type than the shots. Where a finding depends on this, it says so.

Contrast ratios below are WCAG 2.x, computed from the `theme.rs` hex values.

---

## 1. What works well (keep it)

- **A coherent, restrained palette.** Warm browns with one gold accent read as "RuneScape"
  without copying Jagex art. Text contrast is excellent: TEXT on PANEL 9.7:1, LABEL on BG
  8.0:1, GOLD_INK on PANEL 7.7:1, MUTED on PANEL 4.9:1. The palette is defended by tests
  (`theme.rs:265-289`) and `muted_on()` handles the hover/selected case properly. Rare rigour.
- **Crisp pixel fonts by construction.** `crisp_size()` (`theme.rs:114`) snaps the RS faces to
  whole 16-px em multiples, so the glyphs never blur. Keep this whatever direction you pick.
- **The left-click marker on swap chips** (gold 3 px bar + gold ink, `widgets.rs:241-243`) is
  the best piece of visual language in the app: it tells you at a glance what the left-click
  will be, and the edit-mode rows reuse it (`phone-06`, `phone-07`). The dashed edge for a
  deprioritised option (`phone-05`, Baker: "Talk-to", "Trade") is a clean, game-faithful idea.
- **Edit-mode option rows** (`widgets.rs:264`, `phone-06`, `desktop-06`): drag handle, name,
  deprioritise, remove — all inside one framed row, 44 pt tall, width capped at 560 so the
  controls stay near the name on desktop. Clear and touch-safe.
- **Bank screen is instantly recognisable**: side tag tabs with item icons, an 8-column grid,
  whole-pixel icon scaling (`picker.rs:48-50`), selected slot with gold border + soft glow
  (`widgets.rs:120-132`). An OSRS player knows where they are.
- **The bottom action bar** ("+ New swap", "+ Add items", "+ Hide items") gives each editing
  screen one obvious primary action at thumb reach on the phone.
- **Dialogs** dim the background properly (BACKDROP at ~72 %) and keep a consistent title /
  body / buttons order (`phone-02`, `phone-03`, `phone-10`).
- **Semantic colour exists and is used sparingly**: green OK, gold "Unsaved", red Delete and
  red remove-x only.

---

## 2. Findings

### High

**H1. The Sync screen's account list has no hierarchy; the red "Delete…" buttons are the
loudest thing on the screen.** (`phone-01`, `phone-01b`, `laptop-01`, `desktop-01`;
`ui/sync/mod.rs:1851-1890`, `ui/sync/dialogs.rs:174-182`)
Each account is a plain TEXT label followed by 3–4 identical outline buttons and then a red
filled button on its own row. With four accounts the phone screen is 16 buttons tall; the eye
lands on the four red blocks first (the only filled, saturated shapes), then wanders. The
account name — the thing you are choosing — is the *weakest* element in each group (body
size, no weight, no container). Nothing separates one account from the next except a 2 pt
`add_space` (`mod.rs:1853`), so "Delete…" visually belongs as much to the account *below* it
as to the one above (`phone-01`: "Delete…" sits 30 px above "Test Main · u0" but 80 px below
its own buttons). The "Delete on its own row" choice is right for safety, but done as a
repeated full-strength red button it makes the most dangerous, least frequent action the
dominant visual motif of the main screen.
*Fix direction:* one card per account (PANEL/BAR frame, name as a card title in LABEL weight,
file/status meta in MUTED), primary action ("Open copy") as the one filled button, the rest
as secondary, and Delete demoted to a red *text* or outline button at the card's trailing
edge — or moved behind an overflow "⋯" / the existing Choose Option long-press menu.

**H2. Pixel-font labels hurt legibility where they carry data, not chrome.**
(`phone-03`, `phone-04`, `phone-01b`, `phone-08`; `widgets.rs:468-483`, `widgets.rs:95-99`)
- Checkbox and radio labels use `label_style()` (Bold pixel, `widgets.rs:470`). In the Push
  dialog (`phone-03`) every account name is a long bold pixel string; "6543" renders as
  "6S43" and "u10" as "υ10" — digits and letters that identify *which account you are about to
  overwrite* become ambiguous exactly where a mistake is costly.
- The pixel lowercase "f" reads as a capital: "Game folder" shows as "Game Folder", the tag
  "Farming" as "Farming"/"Farming" with an F-like glyph (`phone-01`, `phone-08`).
- All-caps + 0.5 letter-spacing panel titles ("OPEN FOR EDITING", `widgets.rs:95`) in a pixel
  face are the hardest text on screen to read, yet they are the section labels.
- Collapsible "GAME FILES" sub-heads then repeat account names in bold pixel
  ("Wwwwww… 6789 · u0", `phone-01b`) — the same name appears in sans 300 px higher.
With the real RS fonts installed (Plain 12 for body) this gets worse, not better: *everything*
becomes pixel text, including the push-confirm's 12 long "copy -> account: file" lines.
*Rule to adopt:* pixel faces for **chrome and game vocabulary** (screen/section titles,
buttons, tab labels, swap option names, tag names — things the player sees in-game); a
readable face for **data and prose** (account names, file paths, numbers, notes, checkbox
labels, dialog bodies).

**H3. Two different tab components with two different fonts, stacked on the same screen.**
(`phone-05`, `phone-07`, `desktop-06`; `widgets.rs:547-598` vs `widgets.rs:601-635`)
The Swaps screen shows three tab rows: the screen bar (`segmented`, **body** font, boxed),
"Entry swaps / Alt swaps" (`underline_tabs`, **bold pixel** font, underlined), and the filter
row All/Withdraw/… (`segmented` again, body font). Then the guided add (`phone-07`) adds a
fourth (Item/NPC/Worn/…). The *top-level* navigation is in the plainest type, the *second*
level is in the most emphatic type, and the third looks identical to the first. Hierarchy is
inverted, and the filter chips look like primary navigation. Also note the filter row (`phone-05`)
and the screen bar use exactly the same selected style, so "All" reads as a screen.
*Fix direction:* one style per level — L1 screen nav (bottom bar on phone / sidebar on desktop
with icons, pixel label), L2 sub-tabs (underline, pixel), L3 filters (small pill chips in body
font, lighter selected state: SELECTED_FILL, no gold border).

**H4. The bank grid is dominated by empty boxes; the item content is small.**
(`phone-08`, `phone-09`, `desktop-08`, `phone-landscape-08`; `ui/bank/grid.rs:114,127,138-141`)
Every empty cell is painted as a full INSET square with a BORDER edge, and the grid is padded
with empty rows to fill the viewport (`rows_of(..).max(fill)`, `grid.rs:127`). On `phone-08`
roughly 60 % of the grid is empty boxes; the eye reads a spreadsheet, not a bank. In the game,
bank slots are *not* boxed — items float on the background, which is what makes a tag layout
readable as a picture. On desktop the cell is capped at 60 pt (`grid.rs:114`) and whole-pixel
scaling keeps the 36×32 sprite at 1× (`picker.rs:50`), so icons occupy ~35 % of each cell
(`desktop-08`), and the grid fills 35 % of the window width with a dead right half.
*Fix direction:* draw empty cells as a faint dot or 1 px corner ticks (or nothing, with a
subtle 8-column guide), keep boxes only on hover/drop target; allow 2× sprite scaling when the
cell is ≥ 72 px; on desktop let the grid sit in a centred bank-window frame with the item
panel docked beside it (it already docks right at ≥ 720 pt, `bank/mod.rs:26`, but at a
distance — see `desktop-09`, 800 px of empty space between grid and panel).

### Medium

**M1. Primary vs secondary buttons are barely distinguishable.** (`phone-01` Save/Discard,
`phone-02`, `phone-07` "Add swap" vs "Close"; `widgets.rs:393-414`)
PRIMARY_FILL `#312920` vs plain BG `#181410` is 1.28:1; the difference is a slightly lighter
edge (PRIMARY_EDGE, 4.4:1 vs BORDER 1.5:1) and a 1 px top highlight. At phone distance "Save"
and "Discard" look like the same button. Plain buttons on PANEL are a darker box with a
1.4:1 border — below the 3:1 WCAG 1.4.11 guidance for component boundaries; the label alone
signals "button".
*Fix:* give primary a real fill (gold-brown, e.g. `#6b4a22` with HEADING ink, or the in-game
orange-on-stone look), and raise interactive-control borders to ≥ 3:1 (`#7a6a52` = 3.5:1 on
BG, 3.2:1 on PANEL). Keep BORDER for passive frames and grid cells.

**M2. Disabled state is nearly invisible.** (`widgets.rs:394`) Disabled = BAR fill, BORDER
edge, MUTED ink (4.5:1). Enabled plain = BG fill, BORDER edge, LABEL ink (8.0:1). Disabled
buttons look like slightly dimmer enabled ones. On the Sync screen "Discard" is disabled when
nothing is dirty; the user can't tell without tapping. Note too that "Save" is enabled even
with no unsaved changes (`sync/mod.rs:1804` only checks `idle`), so the primary styling
advertises an action that does nothing useful.
*Fix:* disabled = transparent fill, dashed or 50 %-alpha edge, ink ≈ 3:1 (e.g. `#6a5e4e`),
no text shadow; disable Save when `dirty.is_empty()`.

**M3. Gold is overloaded: selection, left-click, focus, hover ink, "unsaved" and the active
tab all share GOLD / GOLD_INK.** (`app.rs:393`, `sync/mod.rs:1801`, `widgets.rs:226,584,621`)
"1 unsaved" in the top bar (`phone-01`) is the same ink as the selected "Sync" tab beside it
and reads as a fifth tab label. The theme already has WARNING `#e0b04a` (8.4:1) unused for
this. *Fix:* reserve one "attention" treatment for unsaved state — a dot/badge on the Sync
tab plus a pill ("● 1 unsaved") in WARNING on a dark amber fill — and keep GOLD for
selection.

**M4. Vertical rhythm is uneven; spacing is ad hoc.** (`phone-01`, `laptop-01`, `desktop-01`)
File-status lines are ~34 pt apart (each `horizontal_wrapped` row takes the 44 pt
interact height, `theme.rs:237`) while the title above is 24 pt and "Unsaved:" is 28 pt;
`delete_row` adds another item_spacing gap (`dialogs.rs:175`); account blocks are separated
by only 2 pt. Spacing values in code: 2, 3, 4, 6, 8, 10, 12, 16 (`widgets.rs:107,112,216,345,
456`, `sync/mod.rs:636`, `bank/mod.rs:31`). *Fix:* a 4-pt scale (4/8/12/16/24/32) with named
tokens (`SPACE_XS..XL`), static text rows not padded to touch height, and ≥ 16 pt between
groups vs ≤ 8 pt within.

**M5. Swap list cards waste the line's main row.** (`phone-05`, `desktop-06`;
`ui/swaps.rs:853`) Each line is: icon + name, then chips, then an "Edit" button on its own row.
Three rows per swap; on the phone only ~5 swaps fit per screen. NPC lines without an icon
leave a blank 32 pt gutter (`phone-05` "Baker", "Banker") so names jump between two x-positions.
*Fix:* put Edit as a trailing icon/text button on the name row (as edit mode already does
with "Delete line / Done"), and give icon-less lines a placeholder glyph (NPC head silhouette,
or a generic "chat" mark) so names align.

**M6. Desktop is the phone layout stretched.** (`desktop-01`, `desktop-08`, `desktop-09`,
`laptop-11`, `desktop-06`) Full-width bottom bar 1890 px wide with a 100 px label centred in it
(`desktop-08`); ground-item rows with the name at x=54 and "Remove" at x=1225 (`laptop-11`) —
a 1170 px eye jump per row; sync buttons all hugging the left third. Not a redesign question
for this lens, but visually: cap content width (~720–960 pt) or switch to multi-column
layouts above a breakpoint; on desktop put the primary action top-right of its pane instead of
a full-width footer.

**M7. Push confirm is a wall of repeated text.** (`phone-04`) 12 lines of
"Test Main · u0 copy -> Wwww… · u0: entryswaps.dat". The source repeats 12×, each target 3×.
Group visually: "From **Test Main · u0 copy**" once, then per target account a row with three
small file chips. The button row also wraps "Cancel" onto its own line, away from its siblings.

**M8. The small text at 1× desktop is too small.** (`laptop-05`, `laptop-07`, `laptop-11`)
SMALL_SIZE 12 pt at 1.0 ppp renders the help lines ("150 of 150 lines. Tap an option…") at
~11 px light sans in MUTED — readable but strained, and with RS Plain 11 it is 11 px pixel
text. Use 13–14 pt minimum on desktop, or snap small to the 16 px RS em at 1×.

### Low

**L1. Fallback item cell design.** (`phone-08`, `desktop-08`; `picker.rs:54-59`) The fallback
draws an inner box *inset 2 px* and the id centred in Small. At phone size the five-digit ids
("22871", "22929") are wider than the inner box and overflow its edges, and the herb labels
("TOR", "S", "A") paint over the number (`phone-08` row 6). In the add dialog the fallback is
an *empty* square with the id far right in MUTED (`phone-10`), a different treatment for the
same state. *Fix:* fallback = item's first letters (e.g. "Ra" for Ranarr) or a generic
"?" sprite silhouette in MUTED, id only in the tooltip; never a box inside a box; one fallback
everywhere (grid, rows, picker).

**L2. Herb/short labels are white sans on the sprite.** (`phone-08` "K", green "K";
`herb_labels`) White `MENU_VERB`-like ink and a different typeface from everything else in the
grid. In-game these overlays are the small RS font in yellow/white with a 1 px black shadow —
use the RS Small face + shadow, consistently bottom-left.

**L3. Text shadow on everything.** `shadowed()` (`widgets.rs:85`) puts a 1 px black shadow
under labels, plain buttons, tab labels. On the dark surfaces it adds nothing but a smeared
look at 1× (`laptop-01` button labels). Keep it only where text sits on imagery (grid
overlays, item icons).

**L4. "OK" status words could be icons.** (`phone-01`) Three "OK"s in green next to file names
use colour + word; fine for accessibility, but a ✓ glyph + MUTED "OK" would quiet the block
and leave colour for the one line that matters ("Unsaved: …").

**L5. Selected side tab vs selected slot use the same gold box.** (`phone-09`) The active tag
tab and the selected item both get gold border + SELECTED_FILL; when both are visible, the
eye can't tell "where I am" from "what I picked". Give the active side tab a connected
"tab-into-panel" treatment (no border on the panel side, PANEL fill) instead.

**L6. Icon-only "+" tag tab** (`phone-08`) uses GOLD ink in a BG box, same as a tag tab. A
dashed edge would mark it as "add" rather than a tag.

**L7. Mouse cursor in desktop shots / item IDs right-aligned without label** (`phone-10`
"99", "5295" in MUTED with no "ID" prefix) — players may read these as quantities.

---

## 3. Visual direction proposals

All three keep: the warm palette's text tokens and their tests, `crisp_size`, the left-click
gold bar, touch-target minimums. They differ in how far they go.

### Proposal A — "Refined RuneScape" (same look, fixed hierarchy) — Effort **S–M**

Keep the brown/gold world; fix type roles, button weight, spacing and grouping.

**Tokens**

| Token | Value | Use | Contrast |
|---|---|---|---|
| BG / PANEL / BAR / INSET | unchanged | | |
| BORDER | `#3e3428` | passive frames, grid | 1.5:1 (decorative) |
| **EDGE_CONTROL** (new) | `#7a6a52` | edges of buttons, inputs, chips | 3.5:1 on BG, 3.2:1 on PANEL |
| **PRIMARY_FILL** | `#5a3d1c` | primary button fill | HEADING on it ≈ 8:1 |
| **PRIMARY_EDGE** | `#cf8a3e` (GOLD) | | |
| **UNSAVED** | WARNING `#e0b04a` on `#3a2e12` pill | unsaved badge | 8.4:1 on PANEL |
| DISABLED_INK | `#6a5e4e` | disabled labels | ~2.9:1 (intentionally low) |
| Spacing | 4 / 8 / 12 / 16 / 24 / 32 | XS..XXL | |

**Type scale and roles** (sizes before crisp snapping)

| Role | Face | Size | Examples |
|---|---|---|---|
| Screen title | Quill 8 / Pixelify | 22 | "Bank", dialog titles |
| Section title | Bold 12, **sentence case**, no letter-spacing | 16 | "Open for editing" |
| Button / tab / chip | Bold 12 (buttons), Plain 12 (chips, swap options) | 16 | "Save", "Deposit-All" |
| Body / data | readable sans (keep Ubuntu or bundle Inter/Noto Sans) | 15 | account names, paths, notes, checkbox labels |
| Meta | readable sans | 13 | "150 of 150 lines", timestamps |

i.e. body/small chains get a **readable sans first**, RS Plain fonts only on game-vocabulary
widgets (chips, option rows, tag names, Choose Option menu).

**Sync, phone (sketch)**

```
┌ Sync  Swaps  Bank  Ground ──────── ● 1 unsaved ┐
│                                                 │
│ Open for editing                                │
│ ┌─────────────────────────────────────────────┐ │
│ │ Test Main · u0 copy                         │ │
│ │ ✓ entryswaps  ✓ entryswapsalt  ● prefs2     │ │
│ │ [■ Save ■]  [ Discard ]                     │ │
│ └─────────────────────────────────────────────┘ │
│                                                 │
│ Accounts                                        │
│ ┌─────────────────────────────────────────────┐ │
│ │ Wwwwwwwwwwww Wwwwwwww 6789 · u0          ⋯  │ │
│ │ [ Open copy ]  [ Game folder ]              │ │
│ ├─────────────────────────────────────────────┤ │
│ │ Test Main · u0                (open)     ⋯  │ │
│ │ [ Open copy ]  [ Game folder ]              │ │
│ └─────────────────────────────────────────────┘ │
│   ⋯ = Choose Option: Backups… / Remove… /       │
│       Delete… (red verb)                        │
└─────────────────────────────────────────────────┘
```

**Bank grid:** empty cells as 1 px corner ticks in BORDER; filled cells unboxed; hover/drop
shows the INSET box. **Tabs:** L1 boxed segmented (pixel label), L2 underline (pixel), L3
filter pills (sans, no gold edge).

*Trade-offs:* lowest risk, keeps the user's intended look; still a phone layout on desktop
(pair with a width cap). *Effort:* mostly `theme.rs` (tokens, font chains), `widgets.rs`
(button looks, tick_row font, caps_title, segmented variant), `sync/mod.rs` account card,
`grid.rs` empty-cell painting. S for tokens/fonts, M for the account cards.

### Proposal B — "Game interface" (lean into OSRS chrome) — Effort **M–L**

Make it feel like an in-game interface opened on your phone: stone-brown frames, orange titles,
the bank as the bank.

**Tokens**

| Token | Value | Use |
|---|---|---|
| SURFACE | `#2b2621` (stone) | windows |
| FRAME_DARK / FRAME_LIGHT | `#1a1714` / `#4a4136` | 2-tone 1 px bevel on windows (drawn, no art) |
| TITLE_ORANGE | `#ff981f` | window titles, 7.0:1 on SURFACE |
| INGAME_YELLOW | `#ffff00` | counts / short labels on items, 14:1 |
| TEXT | `#d3c2a3` (keep) | |
| BUTTON | `#3e3529` fill, FRAME bevel, pressed = inverted bevel | |
| Type | Quill 8 titles 22, Bold 12 buttons 16, Plain 12 game text 16, readable sans 15 for data | |
| Spacing | 4 / 8 / 16 / 24 | |

**Bank, phone (sketch)**

```
┌ ≡  Bank ─────────────────────────── ● 1 ┐
│┌──┐ ╔═════ Farming (46) ═══════════╗    │
││🧥│ ║ ·  ·  ·  · 🌱 🪣 ⛏ 🍒        ║    │
│├──┤ ║ 🧥 ·  ·  · 🥣 🧪 🧥 🧤         ║    │
││🏠│ ║ ✂  ·  ·  · 🧥 🪢 ✂ ·         ║    │
│├──┤ ║ K               (unboxed     ║    │
││🗡│ ║ 🌿 🌿 ·  · 🫐 📿 🧥 ✂  items) ║    │
│├──┤ ╚══════════════════════════════╝    │
││ +│                                     │
│└──┘ [■■■■■■■■■ + Add items ■■■■■■■■■]   │
└─────────────────────────────────────────┘
```

*Trade-offs:* strongest identity; players will love it. But bevels and orange titles add
visual noise to the form-heavy Sync screen, the line to "imitating Jagex UI" needs care (draw
everything, no sprites), and the bevel painter is new code across every component. Data text
must still use a readable face or legibility suffers further. *Effort:* M for the painter and
tokens, L to restyle every screen consistently.

### Proposal C — "Modern dark with RS accents" — Effort **M**

A calm, neutral tool UI where *only game content* looks like the game. Best for desktop, and
the one that most improves legibility.

**Tokens**

| Token | Value | Contrast |
|---|---|---|
| BG | `#17181a` | |
| SURFACE | `#202226` | |
| RAISED | `#2a2d32` | |
| EDGE | `#6b6f78` (controls) / `#33363c` (dividers) | 3.5:1 / decorative |
| TEXT | `#e8e4dc` | 14:1 on BG |
| TEXT_2 | `#a9a39a` | 7.1:1 |
| ACCENT (RS gold) | `#d9a441` | 7.9:1; primary fill with `#17181a` ink |
| DANGER | `#e6795f` | 6.2:1 |
| SUCCESS | `#8cc274` | 8.5:1 |
| Radius | 6 (cards), 4 (controls) | |
| Type | Inter/Noto Sans 600 for titles 20, 500 labels 15, 400 body 15, 13 meta; RS Plain 12 **only** for swap options, tag names, the Choose Option menu, item overlays | |
| Spacing | 4 / 8 / 12 / 16 / 24 / 32 | |

**Swaps, desktop (sketch)**

```
┌──────────┬───────────────────────────────────────────────┬──────────────────────┐
│ ▸ Sync   │ Entry swaps   Alt swaps            [+ New swap]│ Battlestaff          │
│ ▸ Swaps  │ ┌ Search swaps ─────────┐  (All)(Withdraw)(..) │ ≡ Deposit-All   ↓ ✕ │
│ ▸ Bank   │ └───────────────────────┘                      │ ≡ Deposit-5     ↓ ✕ │
│ ▸ Ground │ 🪄 Battlestaff  ▌Deposit-All Deposit-5 …   ✎   │ ≡ Deposit-10    ↓ ✕ │
│          │ 🪄 Battlestaff  ▌Buy 50  Buy 1  Buy 5 …    ✎   │ …                    │
│ ● 1      │ 🧝 Baker        ┆Talk-to┆ ┆Trade┆        ✎   │ Available            │
│ unsaved  │ 🧝 Banker       ▌Bank  Talk-to  Collect    ✎   │ (Examine) (+custom)  │
│ [Save]   │                                               │ [Delete line] [Done] │
└──────────┴───────────────────────────────────────────────┴──────────────────────┘
  RS pixel face only inside the chips/rows (game vocabulary); everything else sans.
```

*Trade-offs:* best legibility and the most "desktop-native" result; easiest to make dense
and scannable. It gives up some of the warm RuneScape mood the user explicitly wants — mitigate
by keeping the gold accent and RS type on game content (it then *pops* as game content). Needs
a bundled sans (licence + ~300 KB) and a theme swap; the component code largely stays.
*Effort:* M (theme + font chain + width-aware layout); a light/warm variant of these tokens
could be offered as a setting at little extra cost.

### Recommendation

Do **A now** (it fixes H1–H3 and M1–M4 inside the current look, mostly in `theme.rs` and
`widgets.rs`), and borrow C's **type-role rule** (pixel = game vocabulary and chrome, sans =
data and prose) and its desktop layout skeleton (sidebar nav + list + detail pane) for wide
windows. Treat B as an optional skin for the Bank screen only, where the game metaphor pays off
most.
