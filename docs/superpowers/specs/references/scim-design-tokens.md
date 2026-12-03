# Scim.GG design tokens (reference for the egui editor)

Source: github.com/scimgg/scimgg (MIT code). Paths are repo-relative, line numbers from HEAD as read on 2026-12-02.
Key idea: everything derives from ~12 warm-brown tokens, 1px borders, 2px radius, no blur, no focus rings, pixel fonts at integer scale.

## 1. Colour palette (`src/index.css` :root lines 75-118; mirrored in `src/theme.ts` 30-87)

| Role | Hex | Token / cite |
|---|---|---|
| Panel/modal body (bg-solid) | `#221c14` (rgb 34,28,20) | `--color-bg-solid` index.css:89 |
| Elevated (header, footer bars) | `#2a221a` | `--color-bg-elevated` :90 |
| Surface (buttons, filled slot, rail well) | `#181410` | `--color-surface` :91 |
| Inset (slot/checkbox/track wells) | `#0c0a06` | `--color-surface-inset` :92 |
| Hover surface | `#3e3828` | `--color-surface-hover` :93 |
| Hairline highlight | `rgba(255,255,255,0.05)` | `--color-surface-highlight` :94 |
| Border (default 1px) | `#3e3428` | `--color-border` :95 |
| Border "structure" / hover edge | `#6a5e4e` | `--color-primary-structure` :77 |
| Text primary (body) | `#d3c2a3` | `--color-text-body` :96 |
| Text secondary / label ink / idle control text | `#c3a777` | `--color-secondary` :78 |
| Text muted | `#9c8768` | `--color-text-muted` :97 |
| Text dim (knob off, quietest) | `#625340` | `--color-text-dim` :98 |
| Heading (titles, open section) | `#e2cea3` | `--color-heading` :110 |
| Accent gold/orange (checked, selected border, tick) | `#cf8a3e` | `--color-primary` :75 |
| Accent hover | `#e6ad6a` | `--color-primary-hover` :76 |
| Accent text (hover ink, selected ink) | `#e0a35c` | `--color-accent-text` :111 |
| Selected fill ("primary-dim") | mix(`#c3a777` 12%, `#2a221a`) ~ `#352c21` | `--primary-dim` :83 |
| Danger | `#cf715f` | `--color-error` :99 |
| Success | `#86b46e` | :100 |
| Warning | `#e0b04a` | :101 |
| Info | `#85a3bd` | :102 |
| Disabled | bg `#2a221a`, border `#3e3428`, ink `#9c8768` (no opacity) | OsrsButton.css:20-26 |
| OSRS native text (game-interface only): orange `#ff981f`, orange-hover `#ffac4d`, label `#c8aa6e`, body `#d6c4a8`, muted `#8e7c5e`, info `#60a5fa` | index.css:113-118 |
| Modal backdrop | `rgba(8,6,4,0.72)` | :160 |
| HUD bg / border | `rgba(34,28,20,0.88)` / `rgba(62,52,40,0.25)` | :166-167 |
| Translucent surface / border | `rgba(24,20,14,0.92)` / `rgba(62,52,40,0.5)` | :169-170 |
| Crest title ink | `#0d0803` | `--crest-ink` :143 |
| App stage (behind panels) | `#0f0f14`, radial `#1e1e28 -> #0f0f14 60% -> #050508` | App.css:24-25 |

The screenshot's "~#2a2419" is `#2a221a` / `#221c14`. Root text default is `#ffffff` (index.css:59) but almost nothing uses it.

## 2. Typography

Families (index.css:1-47, `src/theme.ts` 89-111):
- `RuneScape Plain 12` - root default body font (index.css:54). Native em 16px.
- `RuneScape Bold 12` - buttons, checkbox labels, section titles, modal titles, badges. Native em 16px.
- `RuneScape Plain 11` - slot labels, small captions; `.kbd` uses it at 16px.
- `RuneScape Quill 8`, `RuneScape Small` - declared, rarely used.
- `JetBrains Mono, Fira Code, Courier New` - JS-side mono fallback only (theme.ts:92).

Sizes are whole pixels on a 16px grid: 11 (slot labels, badges, small button), 14 (danger btn), 15 (section title), 16 with 20px line-height (buttons, control labels, body), 20 (modal h2, EncounterPanel.css:91), 32/36 (configurer header h2, EncounterConfigurer.css:27-31), crest hero 16/32/48 only (index.css:128-134). Tracking: slot label `1px` uppercase; badges `0.08em`; section title `0.5px` uppercase. Never fractional.

Text shadow: hard `1px 1px 0 #000` on Bold labels/buttons/titles (OsrsButton.css:7, OsrsCheckbox.css:199, CollapsibleSection.css:248, EncounterPanel.css:93); primary button none (OsrsButton.css:70). Crest/hero titles: 1/2/3px hard offset in `#0d0803` scaled with glyph size (index.css:144-146), optional 4-way 1px rim over live content (:151). No blur anywhere.

Rendering: fonts have gasp = bilevel (no AA); size must be an integer multiple of 16 for crisp edges (App.css:393-396). The "large display title" is Bold 12 at 32px with the 1px shadow.

### Sourcing and licensing (precise)
- The five TTFs are NOT committed. `scripts/assets/generateFonts.ts:1-98` builds them at setup time from the OSRS game cache (sprite index 8 font groups 494-497, advance widths index 13) with the project's own bitmap-to-TTF writer (`scripts/assets/bitmapFont.ts`). Embedded copyright string (generateFonts.ts:98): "Glyphs from the Old School RuneScape game cache, (c) Jagex Ltd."
- `THIRD_PARTY_NOTICES.md:199`: cache is "Jagex's game data. OpenRS2 archives the cache; it does not license it"; the TTF writer is the project's MIT code; :206 "claims no license or permission from Jagex"; Fan Content Policy linked :203-205.
- Verdict: game-cache-derived Jagex IP. Not OFL, not a fan font under an open licence. MIT covers only the generator code. Do not copy the generated TTFs or glyph data into our repo. Options: build locally from the user's own cache (what scim does) or ship an openly licensed substitute.
- Scim itself uses no OFL pixel font. Candidate substitutes (verify each licence before bundling): Pixelify Sans (OFL), Silkscreen (OFL), Press Start 2P (OFL), Monocraft (OFL), Departure Mono (OFL), Fusion Pixel (OFL), Terminus (OFL), m5x7/m6x11 by Daniel Linssen (free incl. commercial, credit requested). For OSRS feel: Pixelify Sans or m6x11 at 16px/32px integer sizes plus a `+1,+1` black shadow.

## 3. Component recipes

### Panel / modal card (`EncounterPanel.css:26-47`, tokens index.css:157-163)
- Fill `#221c14`, border `1px #3e3428`, radius 2px.
- Shadow: `0 16px 32px rgba(0,0,0,.6)` plus inset 1px ring `rgba(62,52,40,.5)` (index.css:163). No bevel, no gradient: depth is flat tonal steps (header/footer `#2a221a`, rail well `#181410`, body `#221c14`).
- Header: padding 12/12/12/16, bg `#2a221a`, bottom border `1px #3e3428` (EncounterPanel.css:53-62). Footer: padding 12/16, gap 8, right-aligned, bg `#2a221a`, top border 1px `#3e3428` (:459-468). Side rail: `#221c14`, left border 1px, padding 16 (Configurer.css:85-107).
- Section frame (loadout box): bg `#181410`, border 1px `#3e3428` (EncounterPanel.css:266-268).
- Open animation 0.2s `cubic-bezier(.2,.8,.2,1)`, opacity 0 + translateY(12px) to rest.
- Draggable-panel move affordance: 1px dashed `#c3a777`@30%; active border `#cf8a3e`@60% + glow (DraggablePanel.css:58-90).

### Item slot (`EncounterPanel.css:493-542, 552-607`)
- Equipment cell 46x46 (grid gap 2); inventory cell 36x36 content + 1px border (44 on touch). Radius 0 (square).
- Empty: fill `#0c0a06`, border `rgba(255,255,255,.05)` (equipment) / `#3e3428` (inventory, editable). Filled: fill `#181410`, border `#3e3428`.
- Hover: fill `#3e3828`, border `#6a5e4e`, 0.15s.
- Selected: fill `#352c21`, border `#cf8a3e`, glow `0 0 10px rgba(207,138,62,.12)` on an overlay; label ink `#e0a35c`. Selected wins over hover. Keyboard focus: border `#cf8a3e` + inset 1px `#cf8a3e` (EquipmentSettings.css:28-32, 35-55).

### Slot label (EncounterPanel.css:521-538)
Plain 11, 11px, UPPERCASE, `letter-spacing 1px`, line-height 1, centred, 2px gap to icon. Ink `#9c8768` empty, `#c3a777` filled/editable, `#e0a35c` selected.

### Buttons (`src/components/ui/OsrsButton.css`)
- Base: fill `#181410`, border 1px `#3e3428`, radius 2, Bold 12 16px, ink `#c3a777`, shadow `1px 1px 0 #000`, line-height 20, padding 8x16, transition 90ms (:1-18, :55-59).
- Hover: fill `#3e3828`, border `#6a5e4e`, ink `#e0a35c` (:41-45). Active: fill `#0c0a06` (:47-49).
- Disabled: fill `#2a221a`, border `#3e3428`, ink `#9c8768` (:20-26). aria-disabled off-state: transparent fill (:33-39).
- Primary (one per view): fill mix(`#c3a777` 8%, `#2a221a`) ~ `#312920`; border mix(`#c3a777` 52%, `#6a5e4e`) ~ `#9a8562`; top edge mix 85% ~ `#b79d70`; bottom edge `#6a5e4e`; ink `#e2cea3`; no text shadow (:62-71). Hover fill mix 18% ~ `#3e3425`, border `#c3a777` (:73-77). Active fill `#0c0a06`, border `#6a5e4e` (:79-82).
- Danger: ink `#cf715f`, border mix(`#cf715f` 35%, `#3e3428`) ~ `#7c4f43`, 14px; hover border `#cf715f`, fill `#3e3828` (:93-104).
- Ghost: transparent fill/border, ink `#c3a777`; hover fill `#3e3828`, ink `#d3c2a3`, border `#3e3428` (:106-118).
- Small: padding 2x6, 11px (:84-87). Footer primary min-width 176px (EncounterPanel.css:477-479).

### Checkbox (`src/components/ui/OsrsCheckbox.css`)
Box 16x16, fill `#0c0a06`, border 1px `#3e3428`, radius 2 (:152-164). Hover: border `#6a5e4e`, fill `rgba(255,255,255,.05)`. Checked: border `#cf8a3e`, tick = 4x9 box with 2px `#cf8a3e` right+bottom strokes rotated 45deg, margin-top -2 (:171-190). Label: Bold 12 16px, `#c3a777`, `1px 1px 0 #000`, hover ink `#d3c2a3`, gap 8 (:194-205). Disabled: opacity .5.
Toggle variant (OsrsToggle.css:1-60): 28x14 track `#0c0a06`, 1px border, radius 7; 8px round knob ~ `#7f6d52`; ON fill mix(`#cf8a3e` 24%, `#0c0a06`) ~ `#35230f`.

### Segmented control / chip group (`EncounterConfigurer.css:262-327`)
- Container: fill `#181410`, border 1px `#3e3428`, radius 2, gap 0, padding 0 (:311-317).
- Segment: Plain 12 16px/20, padding 5x8, min-height 32 (44 touch), fill `#181410`, ink `#c3a777`, border transparent, radius 0 (:272-322).
- Hover: fill `#3e3828`, border `#6a5e4e`, ink `#d3c2a3` (:295-299).
- Active: fill `#352c21`, border 1px `#cf8a3e`, ink `#e0a35c`; unchanged on hover (:303-309). Standalone chips (contract options) are the same recipe with 2px radius each.

### Tab bar
No classic tab bar in the files read (desktop top chrome is `launcher/TopChrome.css`, not read). Use the segmented recipe; selected = gold border + accent ink + primary-dim fill.

### Collapsible section header (`src/components/CollapsibleSection.css`)
Full-width, padding 10px 0, no fill, bottom border 1px `#3e3428`, radius 2 (:213-232). Title: Bold 12 15px UPPERCASE, `letter-spacing .5px`, `#c3a777`, `1px 1px 0 #000`, margin-left 10 (:244-254). Hover: fill `#3e3828`, border-bottom `#6a5e4e`, title `#e0a35c`. Expanded: border-bottom `#6a5e4e`, title `#e2cea3`, chevron `#cf8a3e` (closed chevron `#9c8768`, hover `#c3a777`) (:239-284). Chevron rotates 0.2s. Content: gap 8, first child margin-top 12; sections 4px apart (:296-314).
Sub-heads (`configurer-section-head h3`): 16/20, `#c3a777`, count suffix `#9c8768` (EncounterConfigurer.css:168-184).

### Scrollbar (index.css:223-283)
Default: 8px, track `#0c0a06`, thumb `#3e3428` radius 0 with 1px `#0c0a06` border, hover `#3e3828`. Slim (`.panel-scroll`): 4px, transparent track, thumb `#3e3428` radius 2, hover `#6a5e4e`. In-game variant: thumb `#6a5e4e`, hover `#cf8a3e`. Slider (App.css:225-268): track 6px high, fill `#221c14`, 1px `#3e3428`, radius 3, inset shadow `0 1px 2px rgba(0,0,0,.6)`; thumb 14px radius 3 `#c3a777`, hover `#cf8a3e` + border `#6a5e4e`.

### List rows
Rows reuse the chip recipe: `#181410` / 1px `#3e3428`, hover `#3e3828` / `#6a5e4e`, selected `#352c21` / `#cf8a3e` + accent ink. LoadoutPicker.css (1023 lines) and SettingRow.css were only skimmed, so exact row paddings are not confirmed.

### Badges / kbd
Badge: Bold 12 11px UPPERCASE `0.08em`, padding 2x8 (EncounterPanel.css:97-110). `.kbd`: Plain 11 at 16px, `#d3c2a3` on `#181410`, border 1px `#6a5e4e`, radius 2, padding 1x5, inset top highlight `rgba(255,255,255,.05)` (App.css:389-409).

### Modal + bottom action bar
Overlay z 1200, padding 24, backdrop `rgba(8,6,4,.72)`; card 560px default, configurer `min(920px, 100vw-48)` x `min(800px, 100vh-48)` (EncounterPanel.css:1-47, Configurer.css:2-10). Footer is the action bar (see panel): secondary/back left, primary right with 176px min width; status summary text in muted ink.

### Mobile (breakpoints `max-width: 720px`, `max-height: 540px` landscape; EncounterConfigurer.css:980, 1359, 1418; App.css:373)
- `@media (pointer: coarse)`: buttons min 44x44 (OsrsButton.css:120-125); checkboxes, segments, loadout actions 44px high; slot size 44px (Configurer.css:1125-1190).
- Footer one nowrap row, padding 8x12, gap 4; secondary buttons become transparent text actions so the primary is the only filled control; primary `flex:1 1 0; min-width:42%` (:1132-1181).
- Desktop min size 765x503 (App.css:34-38); below that panels reflow.
- No focus rings; pointer/touch only (index.css:177-180).

## 4. Spacing / radius / shadow scale
- Spacing (theme.ts:113-120): 4, 8, 16, 24, 32, 48. Observed: 2, 4, 5/8, 6, 8, 10, 12, 16; slot grid gap 2; column gap 14.
- Radius: 2px everywhere (theme.ts:122-127, `--modal-radius`); 0 for slots, default scrollbar thumb, inner segments; 7px toggle track; 3px slider.
- Borders: always 1px (2px only for tick strokes and move-affordance corner brackets).
- Shadows (index.css:120-123): sm `0 2px 4px rgba(0,0,0,.4)`, md `0 8px 16px .5`, lg `0 16px 32px .6`, glow `0 0 10px rgba(207,138,62,.12)`.
- Motion: 90ms buttons, 150ms slots/checkbox, 200-250ms collapse, easing `cubic-bezier(.2,.8,.2,1)`.

## egui mapping hints
- Visuals: `window_fill`/`panel_fill=#221c14`, `extreme_bg_color=#0c0a06`, `faint_bg_color=#181410`, noninteractive stroke 1px `#3e3428`, inactive weak_bg `#181410`, hovered `#3e3828` + stroke `#6a5e4e`, active `#0c0a06`, `selection.bg_fill=#352c21`, `selection.stroke=1px #cf8a3e`, `hyperlink_color=#e0a35c`, text `#d3c2a3`, corner radius 2, window shadow offset (0,16) blur 32 `#00000099`.
- Drop-shadow text: paint text twice (black at +1,+1 first).
- Slots, segmented control and collapsible headers need custom painting (`rect_filled` + `rect_stroke` with `StrokeKind::Inside`).
