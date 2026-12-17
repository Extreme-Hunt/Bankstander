# bankstander: theme and RuneScape fonts (design addendum)

Addendum to `2026-12-02-bankstander-design.md`. Date: 2026-12-02.

## Why

The user wants the app to look professional and polished, like Scim.GG
(https://github.com/scimgg/scimgg, MIT). The reference is its loadout and
encounter screens: equipment and inventory slots, checkboxes, segmented
controls and the bottom action bar. The phone is the main target.

## Goals

- One shared theme and one set of styled components, used by every screen
  (Sync, Swaps, Bank, Ground items).
- The real RuneScape fonts (Plain 11, Plain 12, Bold 12), built on the user's device
  at run time. They are never bundled in the APK or the repo. *Superseded
  (2026-12-17):* Quill 8 was built too at first; no text used it, so it is no longer
  built.
- A good-looking fallback when the fonts can't be built.

## Non-goals

- Copying Scim's CSS, its assets, or anything Jagex-owned into the repo.
- Theme options or a light mode.
- Pixel-perfect matching of the game's own interfaces.

## Approaches considered (fonts)

1. **Read the local game cache** (official client or RuneLite on PC; the
   Android app's cache through `su`). This works: the four fonts were found by
   name hash in both PC caches. But it needs a JS5 `.idx`/`.dat2` reader, and the
   Android cache path is still unverified.
2. **Download only the font groups from the OpenRS2 archive** (what Scim.GG
   does with a whole cache at setup). Verified: `GET
   https://archive.openrs2.org/caches/runescape/2778/archives/8/groups/495.dat`
   returns 1680 bytes, and `.../archives/13/groups/495.dat` returns 137 bytes.
   This needs no install and no root, and works the same on PC and phone.
3. **Free pixel font only.** Simplest, but not the real look.

**Chosen:** the user chose real fonts built locally, with a fallback. Option 2
is the simplest way to get there: the same idea as Scim.GG, but downloading
about 8 small files instead of a whole cache. Option 1 is not built. Option 3 is
the fallback.

## Design

### Fonts

- **Pick the cache:** fetch `https://archive.openrs2.org/caches.json` and take
  the newest entry with `game == "oldschool"` and `environment == "live"`.
  User-Agent `bankstander`, with no personal data.
- **Find the fonts:** look up the font groups by name hash (`p11_full`,
  `p12_full`, `b12_full`, `q8_full`) in the reference tables, archive 255 groups
  8 and 13, also fetched per group. Today these are groups 494 to 497.
- **Read the data:** fetch each font's group from index 8 (sprites) and from
  index 13 (metrics). Decode the JS5 container (none, bzip2 or gzip). Decode the
  sprite group: 256 glyph frames, with the palette and offsets taken from the
  footer. Check for exactly 256 glyphs and 257 metric bytes (advances plus
  ascent); otherwise treat the build as failed.
- **Build the TTF:** turn each glyph into one square outline per run of lit
  pixels, ported from Scim.GG's MIT `scripts/assets/bitmapFont.ts`. The result
  is a TTF in memory, loaded with `FontData::from_owned`.
- **Store it:** keep the generated TTFs in the app's data folder, next to the
  item-list cache, and use them at start-up. A "Refresh fonts" button sits next
  to "Refresh item list" on the Sync screen. Writes are atomic, and an existing
  good font is never replaced by a failed build.
- **Fallback chain:** RuneScape font → bundled pixel font (Pixelify Sans, OFL)
  for titles and labels → egui's default sans for body text. *Superseded
  2026-12-16 (desktop follow-ups):* a "Font" setting picks RuneScape (every text
  role in a RuneScape face, each falling back per glyph to Noto Sans) or Noto Sans
  (bundled, OFL) for everything; Noto Sans is also used while the RuneScape fonts
  aren't built. Pixelify Sans and egui's Ubuntu are no longer shipped.
- **Crispness:** use pixel-font sizes that are whole multiples of the cell
  height at the screen's own `pixels_per_point` (before Interface size), the
  nearest to the role's Noto Sans size. *Amended 2026-12-16:* Interface size scales these
  by exactly its factor ("scale it anyway"), so text is crisp at 100 % and 200 %
  and slightly soft at 125 % and 150 %; we accept that. *Superseded (2026-12-17):* a
  face is sized by its capitals, not its em: each role's capitals stay within 15 % of
  its Noto Sans capitals (`theme::RS_CAP_TOLERANCE`), at the whole pixel scale nearest
  them within that band (crisp); when no whole scale is within it (a coarse pixel at
  some screen scales, like 1.25 px per point), exactly Noto's capitals, not crisp (see
  `theme::rs_sizes`).
- **Character set:** cp1252 only. Missing characters fall through to the
  fallback fonts.

### Theme: Scim.GG tokens

Full reference: `docs/superpowers/specs/references/scim-design-tokens.md`.

**Palette:**
- Surfaces: `#181410`, panel `#221c14`, header and footer bars `#2a221a`, inset
  wells and slots `#0c0a06`.
- Borders: `#3e3428`, 1px. Hover: `#3e3828` fill with a `#6a5e4e` edge.
- Text: body `#d3c2a3`, labels `#c3a777`, muted `#9c8768`.
- Accent: gold `#cf8a3e`; selected and hover ink `#e0a35c`; selected fill
  `#352c21`.

**Shape:** 1px borders, 2px corner radius, no bevels or blur.

### Shared components (`ui/widgets.rs`)

- **Panel:** a framed section.
- **Item slot:** an inset square with an optional small-caps label. Hover and
  selected-gold states, with a soft glow when selected.
- **Chip:** the swap option. "Left-click" and "deprioritised" variants.
- **Buttons:** normal and primary.
- **Checkbox:** gold tick.
- **Segmented control:** used for the screen tabs and sub-tabs.
- **Collapsible section:** a chevron, with the title in gold when open.
- **Bottom action bar:** one wide primary button.
- **Confirm modal.**

Touch targets are at least 44 dp on Android.

- Added by the user (2026-12-02), from scim.gg screenshots:
  - **Choose Option menu** on long-press (Android) / right-click (desktop): near-black box, thin dark-tan border, header "Choose Option" in tan, entries as white verb + gold target name ("Remove **Radiant oathplate chest**"), "Cancel" last. Used for per-item / per-line actions (swap lines, bank items, tags).
  - **Tooltip**: dark box, gold title line, cream body; hover on desktop, long-press-and-hold on Android when the element has no menu.
  - **Underlined tabs**: sub-tabs with the active one in gold text and a gold underline (scim's Audio / Keybindings).

### Restyle and polish in the same pass

- **Sync screen:** result lines name the profile and the target, for example
  `u10 entryswaps.dat -> current/entryswaps_u10.dat`, and show backup paths
  relative to the sync folder.
- **Header:** the item counter no longer wraps at phone width.
- **Swaps view:** moves to the shared components.

## Plan impact

Two tasks are inserted before Task 11, and Tasks 11 and 12 then build on the
components:

- **Task 10b:** theme, components, fallback fonts, and the restyle of Sync and
  Swaps.
- **Task 10c:** RuneScape fonts from OpenRS2. The cache-group client, the sprite
  and metrics decode, and the TTF writer go in a new crate,
  `crates/osrs-fonts`. The UI part is the "Refresh fonts" button and
  loading at start-up.

## Left to the builder

- Exact sizes and spacing within the token scale.
- Whether `osrs-fonts` reuses `osrs-items`' HTTP client.
- The exact square-merging in the TTF writer.

## Addendum 2 (2026-12-03): swap editing redesign and full menu options

User feedback from the phone (APK v9): the swap editor's edit mode shows a separate "x"
button next to every option, so it isn't clear which option the "x" removes. The user asked
for a plain list of the options. When adding or editing a swap, they want to see every option
the item or NPC actually has, so they can remove and re-add options easily. This matters
especially for teleport items, and for bank withdraw/deposit swaps. Approved by the user on
2026-12-03.

### Edit mode

- A line in edit mode is a vertical list with one row per option. Each row has:
  - a drag handle
  - the option name
  - a deprioritise toggle (`-` prefix)
  - a remove "x" inside that option's row
- Rows are at least `min_touch()` tall.
- Below the list sits "Available options". These are the options of this item or NPC that the
  line doesn't use yet. Tap one to append it.
- Free text is still possible as a last resort.

### Adding a swap

- After the name is entered, "+ swap" shows the full menu for that name, with the game's
  default order preselected. The user taps options into the order they want, or removes
  them.

### Bank swaps panel

The same list and "Available options" view is used. The option sets are:

- **Withdraw lines:** `Withdraw-1`, `Withdraw-5`, `Withdraw-10`, `Withdraw-X`, `Withdraw-All`,
  `Withdraw-All-but-1`, `Placeholder`, `Examine`, plus any custom `Withdraw-N` already in the
  swap file for this item.
- **Deposit lines:** `Deposit-1`, `Deposit-5`, `Deposit-10`, `Deposit-X`, `Deposit-All`, the
  item's own inventory options (e.g. `Wield`, `Eat`, `Empty`) and `Examine`.

### Where the options come from

- **Source:** the game cache, from the newest oldschool/live cache on OpenRS2. The same
  pipeline as the fonts is used (`caches.json`, then per-group downloads, then JS5 container
  decode).
  - Item definitions: archive 2, group 10.
  - NPC definitions: archive 2, group 9.
- **Fields read:** names, inventory options, ground options, worn options (item params) and
  NPC options. The exact parameter ids and opcodes are recorded at implementation time with
  RuneLite citations.
- **Why not the Wiki:** the Wiki pages list options (e.g. `options = Wear, Monastery
  Teleport, Farm Teleport, Drop`), but the bucket API doesn't expose them. Worn options there
  are written as destinations, not as exact menu text.
- **Storage:** the result is a compact name → options index (items and NPCs) saved on the
  device next to the fonts. It records the cache id/build it came from.
- **Freshness:**
  - At start-up, in the background, the app checks `caches.json` (1.4 MB) for a newer live
    build than the saved one. If there is one, it rebuilds the index.
    - **Changed 2026-12-09 (review fix F10):** the saved index is read in the background,
      and `caches.json` is fetched at most once a day. A newer cache is offered, not built:
      "Newer game menus are out (cache N). Updating downloads a few MB." with an "Update
      menus" button. Without a saved index nothing is checked; "Refresh menus" builds it.
  - A "Refresh menus" button sits next to "Refresh fonts".
  - A failed refresh keeps the existing index.
- **Fallback:** when no index exists or a name isn't found, the options offered are those
  already present in the swap file for that name, plus the bank defaults.
- **No Jagex data is committed:** tests synthesise definitions.

### Landscape (user feedback on APK v11)

On the swaps view in landscape, the fixed header (screen tabs, Entry/Alt tabs, search,
filter, hint) left the list almost no height, and the bottom action bar was drawn over the
rows. When the screen height is short, the header scrolls away with the list, so the list
always gets the space. The action bar sits below the list and never covers it. This applies
to view mode, edit mode and the guided add.

## Addendum 3 (2026-12-03): herb labels (approved by the user: "pretty much the herb plug-in")

**Why:** herb seeds, clean herbs and grimy herbs have near-identical sprites. The user wants
to tell them apart at a glance in the editor, like RuneLite's Item Identification plugin.

**Scope:** editor only (the bank grid, the item picker, and the tag icon strip). The official
game client cannot be changed, and this was said to the user.

**Behaviour:**
- **Label:** a short text drawn at the bottom-left of each matching item slot, in the
  RuneScape small font (or its fallback). It has a 1 px dark shadow so it reads on any
  sprite.
- **Colour:**
  - Seeds and clean herbs are white, as in RuneLite.
  - Grimy herbs use a green tint (builder picks a theme-consistent green) to tell them from
    clean ones. This is an addition to RuneLite.
- **Name length:** Short or Medium, as in RuneLite: "R" / "Ranarr", "TOR" / "Torstol".
  Default Short.
- **Names:** RuneLite's `ItemIdentification` table (BSD-2-Clause; credit Hydrox6 and RuneLite
  in a comment and in the README's third-party notes). Guam, Marrentill, Tarromin,
  Harralander, Ranarr, Toadflax, Irit, Avantoe, Kwuarm, Snapdragon, Cadantine, Lantadyme,
  Dwarf weed, Torstol, Huasca, plus the clean-herb extras (Ardrigal, Rogue's purse, Sito
  foil, Snake weed, Volencia moss). Copy the strings from the source file, not from memory.
- **Matching:** by item name from ItemDb. "<Herb> seed" is a seed. "Grimy <herb>" is grimy.
  The clean herb name is clean ("Ranarr weed", "Dwarf weed", "Guam leaf", "Torstol",
  "Snapdragon", ...). There is no hard-coded item id list; unmatched items get no label.
- **Settings:** a "Display" section on the Sync screen with three switches (Herb seeds, Herbs,
  Grimy herbs) and a Short/Medium segmented choice. Defaults: seeds on (as RuneLite), herbs
  on, grimy on, Short. The settings persist in the app's data dir next to the fonts. A
  missing or corrupt settings file means defaults.
- **Look rule:** the setting uses `ui::widgets`, and the label is drawn by `item_slot` so every
  place that shows an item gets it.

## Addendum 4 (2026-12-03): objects, no bank options off the bank, sort by default, build label

User feedback on the phone:
- "npcs such as banker had no options... it allows me to set withdrawal and deposit options for an npc which is wrong. Check objects as well."
- "regarding the sort button, I think loading and saving should simply sort by default."
- The user's screenshots showed a build from before Task 12c. That's why the build label is added.

- **Objects:** the menu index also holds object (loc) definitions, archive 2 group 6, decoded per RuneLite `ObjectLoader` (actions = ops 30–34; "Hidden" removed). Objects like "Bank booth", "Bank chest" and "Spirit tree" get their real options, as NPCs do. The index format is bumped so the saved file is rebuilt. Names shared by an NPC and an object get the merged option list, NPC options first.
- **Bank options stay on bank lines:** Withdraw-* / Deposit-* / Placeholder are offered only for the Withdraw and Deposit kinds (bank lines and the guided add's Withdraw/Deposit choice). A name the index doesn't know gets only the options already in the file plus "+ custom" (named "custom..." until 2026-12-09), never the bank defaults under Item/NPC/object. With no index at all, the same rule applies.
- **Sorted by default:**
  - **On load:** the swap lists show lines sorted A-Z by name, case-insensitive. The sort is stable, so lines with the same name keep their relative order, which the client relies on. The loaded order counts as the baseline, so loading alone never marks the file unsaved.
  - **On save:** files are written in that order.
  - **New lines:** they land in their sorted place.
  - The "Sort A-Z" button is removed; the action bar keeps "+ swap".
- **Build label:** the Sync screen shows the app version and the git commit it was built from (for example "v0.1.0 · 672e980"), so the user and I can tell builds apart.

## Addendum 5 (2026-12-03): shop menus and profile labels

**User feedback on APK v14:**
- Landscape works.
- Tag checks passed in game (Task 13).
- "There's also menu swap for buy and sell to shops... a battlestaff bank interface entry shouldn't list buy/sell options."
- Custom-X amounts stay as they are: "Deposit-14" and "Deposit-X" are two separate options; don't fold them.
- Profiles: the user chose "Profile + last account".

**Shop lines:**
- **New option kinds:** `ShopBuy` and `ShopSell`, alongside Item/NPC/object, BankWithdraw and BankDeposit.
- **Default menus, in the game's order:**
  - Shop stock: `Value, Buy 1, Buy 5, Buy 10, Buy 50`
  - Inventory while a shop is open: `Value, Sell 1, Sell 5, Sell 10, Sell 50`
  - "Examine" is offered but not preselected.
- **Recognising a line:** a line is a shop line when it has a `Buy <n>` or `Sell <n>` option, or `Buy X` / `Sell X` if the file has them. Shop options are written with a space, not a hyphen.
- **No mixing:** a shop line is never offered bank options, and a bank line is never offered shop options. An item line is offered neither.
- **Filters:** a "Shop" filter tab sits next to Withdraw/Deposit. The category check in osrs-formats is tightened to the same rules. This also fixes the deferred 12e Minor M1: `Bank booth,Deposit-box` is no longer a Deposit line.
- **Guided add:** the kind choice gains Buy and Sell. They aren't added to the bank swaps panel, which is for the bank only.

**Profile labels: superseded (not built).** The user found that swaps, tags and ground items are per Jagex account (`users/<account id>/`), not per profile. See `2026-12-03-bankstander-accounts-design.md`. The text below is kept for history.

**Profile labels (original, superseded):**
- **Where they show:** wherever a profile is named (the Open for editing buttons, the Pull/Push buttons, the game files table, Results), it reads "u0 · <name>".
- **The name:** the string at preferences2 key `0x0234` in that profile's file. Game files use the game's file; current/ copies use the copy.
- **Fallbacks:** with no name, or a file that can't be read, it shows "u0" alone. Names are clipped to fit the 360 px width.
- **Note:** a one-line muted note on the Sync screen says the swaps, tags and settings belong to the phone profile and apply to every Jagex account that logs in on it.
- **Unverified:** that key `0x0234` follows the last logged-in account. The user will check it by logging in with another account and pulling. Until confirmed, the label is only informational and nothing depends on it.

## Addendum (2026-12-15): one bank swap per kind

The owner: "ideally only 1 of each type should ever exist."

- **The rule:** the editor never makes a second withdraw line, or a second deposit line, of a name (in any case: "ranarr weed" counts as "Ranarr weed"). The bank panel lists a line by the same rule: a withdraw or deposit amount (also deprioritised), for the item's name in any case. A line's kind is what `OptionsKind::of_line` says (a withdraw amount such as `Withdraw-14` makes it withdraw, else a deposit amount makes it deposit).
- **"+ New bank swap":** its chooser offers only the kinds the item has no line of yet: with a withdraw line, no `Withdraw-*` chips; with both, "+ New bank swap" is not shown. The hint above the lines is unchanged.
- **"Other option":** Add is enabled only for a bank amount (the formats crate's `is_withdraw`/`is_deposit`, so `Withdraw-14` counts) of a kind the item has no line of. Otherwise Add is disabled and a note says why:
  - a kind the item has: "This item already has a withdraw swap: edit it above." (or "deposit");
  - not a bank amount (a leading "-" included): "Start with Withdraw- or Deposit- and an amount, e.g. Withdraw-14.", or with one kind left "Start with Deposit- and an amount, e.g. Deposit-14." (or the withdraw form). Such text used to make a line the bank view didn't list.
- **Edit:** a line's own menu is offered as before. Its "+ custom" refuses text that would switch the line to a kind another line of the name has: "This item already has a withdraw swap." (or "deposit").
- **Swaps tab, "+ New swap":** with Withdraw or Deposit chosen for a name that has a line of that kind, "Add swap" is disabled and the panel says "<name> already has a withdraw swap: edit it in the list." (or "deposit") instead of the "already has N lines" note.
- **Every edit:** an edit that would still add a second line of a kind (e.g. removing the option that made a line withdraw) is not applied.
- **Existing files keep their lines:** the game writes one line per custom amount (`Withdraw-14` and `Withdraw-500` lines for one item). Such lines are shown and editable as before, never pruned or merged; only adding another is refused.
