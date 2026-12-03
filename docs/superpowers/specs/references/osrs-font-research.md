# OSRS fonts from the local game cache: feasibility research (2026-12-02)

Verdict: **feasible, and checked against the real caches on this PC.** A read-only Python
prototype (it lived in %TEMP% and was not committed) read both local caches:
RuneLite `~/.runelite/jagexcache/oldschool/LIVE` and the official client
`%LOCALAPPDATA%/Jagex/Old School Runescape/data`. In both, it found p11/p12/b12/q8 by name
hash in index 8 and index 13, decompressed them, and decoded 256 frames plus 257 metric bytes
per font (results in §4). Repo abbreviations used below: SG = scimgg/scimgg@HEAD (MIT);
RL = runelite/runelite@master, `cache/src/main/java/net/runelite/cache/` (BSD-2-Clause).

## 1. How Scim.GG builds the fonts

- **Source of the cache: a download, not the local install.** Scim.GG pins one OpenRS2 cache,
  id 2772 (build 242, 2026-11-18), and downloads `https://archive.openrs2.org/caches/runescape/2772/disk.zip`
  (about 213 MB), checking it against a SHA-256 (SG scripts/pinnedCache.ts:39-50,
  scripts/fetch-cache.ts:53-54). The fonts are built at setup time into
  `public/fonts/RuneScape-*.ttf` (SG scripts/assets/generateFonts.ts:1-4,135-141). We do the
  opposite: read the user's own cache at runtime and ship nothing.
- **Where the glyphs come from:** index 8 (sprites) holds one group per font with 256 frames,
  one per CP-1252 byte. Index 13 (fonts) has a group with the **same id** that holds 257 bytes:
  256 advance widths followed by one ascent byte (generateFonts.ts:28-33,41-42,89-98).
- **Group ids are hard-coded, not looked up by name:** p11=494, p12=495, b12=496, q8=497
  (generateFonts.ts:63-67). RuneLite's `FontID` uses the same numbers
  (runelite-api/.../FontID.java:32-37). RuneLite's FontName enum has the cache names
  `p11_full`, `p12_full`, `b12_full` (RL FontName.java:29-31), and `q8_full` is in
  RL resources/djb2.properties:94.
- **Glyph placement:** for a frame, `left = frame.offsetX` and `top = ascent - frame.offsetY`
  (top is measured from the baseline, y up). A pixel is ink when its alpha is above 0. Blank
  frames are skipped, except space (32) and NBSP (160). NBSP gets the space advance when its own
  is 0. Unicode is mapped through a CP-1252 table (generateFonts.ts:79-119). The descender is
  the largest `height - top` (generateFonts.ts:120). The 257-byte form carries **no kerning
  data**: RL FontLoader.java:36-47 reads only the advances and the ascent.
- **Bitmap to TTF** (SG scripts/assets/bitmapFont.ts, 372 lines, no dependencies):
  - 1 font unit = 1 pixel, with `unitsPerEm = 16` (generateFonts.ts:125).
  - Each glyph's ink is cut into horizontal runs per row. A run merges downward while the run
    below spans the same columns. Each resulting rectangle becomes one clockwise 4-point
    contour with every point on-curve (bitmapFont.ts:50-80,170-187).
  - Tables written: head, hhea, maxp, OS/2, hmtx, cmap (format 4), loca (long), glyf, name,
    post v3, gasp. There are no hint instructions, and gasp flags 0 turn grid-fitting off
    (bitmapFont.ts:1-8,204-345).
  - It computes the checksums and checkSumAdjustment itself (bitmapFont.ts:117-124,367-371).
- **Sprite decoder:** decodeSpriteGroup (SG scripts/assets/spriteRecipes.ts:58-110). It matches
  RL SpriteLoader (see §4).
- **What we may copy, and what we must not ship:**
  - Algorithm and code we may copy, keeping the notice: SG's TTF writer, rectangle merging,
    CP-1252 map and glyph placement are MIT. RL's DataFile, Container, IndexData and
    SpriteLoader are BSD-2 and can be ported with attribution.
  - Jagex data we must never ship: glyph bitmaps, advances, ascent and palette. SG says so in
    the font's own copyright string ("(c) Jagex Ltd", generateFonts.ts:124). Build the TTF bytes
    in memory at runtime. At most, cache them in the app's private data directory. Never put
    them in the repo or the APK.

## 2. Cache location on Windows (checked on this PC)

| Client | Directory | Notes |
|---|---|---|
| Official C++ client (Jagex Launcher) | `%LOCALAPPDATA%\Jagex\Old School Runescape\data\` | `main_file_cache.dat2` (269,825,400 B) + `.idx0-25,255`. Its sibling `users\` is the folder this app already syncs (crates/osrs-sync/src/layout.rs:73-80). |
| RuneLite | `%USERPROFILE%\.runelite\jagexcache\oldschool\LIVE\` | `main_file_cache.dat2` (424,240,041 B), updated 2026-12-02 |
| Legacy Java client | `%USERPROFILE%\jagexcache\oldschool\LIVE\` | **Not present** on this PC (checked). Keep it as a last fallback. |

- `C:\ProgramData\Jagex\` contains only `launcher\`, `RuneScape\` (RS3) and `Scratch\`. There is
  no OSRS cache there (checked).
- Suggested probe order: official client, then RuneLite, then legacy. Accept the first
  directory that has `main_file_cache.dat2` and `.idx255`, `.idx8` and `.idx13`.
- Both caches gave the same font groups (same group ids and byte sizes), so either one works.

## 3. Cache location on Android (com.jagex.oldscape.android)

- **Format:** the same JS5 `main_file_cache.dat2` + `.idxN` layout. Mufasa (GPL-3.0, cited only
  as evidence; do not copy its code) pulls `.dat2`, `.idx8` and `.idx13` from the app's `data/`
  directory over ADB (Mufasa-OpenSource `Client code/src/main/java/helpers/cacheHandler/RSCacheHandler.java:45-58`).
- **External-storage candidate (from community code):**
  `/sdcard/Android/data/com.jagex.oldscape.android/files/Old School Runescape/data/`
  (Mufasa `.../cacheHandler/utils/RunescapeCache.java:24-28`). This path is also reachable as
  `/storage/emulated/0/Android/data/...`.
- **Internal-storage candidate (by analogy, not confirmed):**
  `/data/user/<N>/com.jagex.oldscape.android/files/Old School Runescape/data/`. This is the
  parent of the `users/` directory this app already reads as root (layout.rs:59-60). Profiles
  0 and 10 each have their own.
- **Not verified on the device:** no device was attached (`adb devices` listed none). First
  implementation step is to run `su --mount-master -c 'ls -l <both paths>'` and pick whichever
  exists.

## 4. JS5 disk format needed to read one group

- **Files:** `main_file_cache.dat2` and `main_file_cache.idx{0..N,255}`
  (RL fs/jagex/DiskStorage.java:46-47,60).
- **.idx entry:** 6 bytes at `group * 6`: `size: u24 BE`, `sector: u24 BE`. A size or sector of
  0 means the group is absent (RL fs/jagex/IndexFile.java:42,83-102).
- **.dat2 sectors:** each is 520 bytes at `sector * 520` (RL fs/jagex/DataFile.java:40,90).
  - Group id ≤ 0xFFFF: an 8-byte header, `group u16, part u16, next u24, index u8`, then up to
    512 data bytes.
  - Group id > 0xFFFF: a 10-byte header, `group u32, part u16, next u24, index u8`, then up to
    510 data bytes.
  - Check group, part and index in every header (DataFile.java:97-154). Font groups are 494-497,
    so they use the 8-byte form.
- **Container** (RL fs/Container.java:93-171, fs/jagex/CompressionType.java:29-31):
  - Layout: `type u8, clen i32`. For type 0 (none) the body is `clen` bytes. For type 1 (bzip2)
    or 2 (gzip) it is `ulen i32` then `clen` bytes. An optional trailing `revision u16/i32`
    follows.
  - **The bzip2 stream has no `BZh1` header and must be prepended** (RL util/BZip2.java:44-49).
  - OSRS has no LZMA (type 3).
  - Checked on this PC: sprite groups use bzip2, index 13 groups and the reference tables use
    gzip.
- **Reference table** (from index 255, group = index id; RL index/IndexData.java:45-157):
  - Header: `protocol u8` (5-7). If protocol ≥ 6, `revision i32`. Then `flags u8`
    (1 = named, 4 = sized; also 2 = whirlpool, 8 = uncompressed-crc in newer revs, rejected by
    RL), then `count`. The count is a u16 for protocol < 7, a "bigSmart" for protocol 7. A
    bigSmart is a u16, or an i32 with the top bit masked when the first byte ≥ 0x80.
  - Then, in order:
    1. Group-id deltas.
    2. `nameHash i32[]` if named.
    3. `crc i32[]`.
    4. Sizes if sized (2× i32 each).
    5. `revision i32[]`.
    6. File counts, then file-id deltas.
    7. File name hashes if named.
  - Checked on this PC: protocol 7 and flags 5 for both index 8 (8,829 groups) and index 13
    (21 groups).
- **Name hash:** Java-int djb2, `h = c + ((h << 5) - h)` (RL util/Djb2.java:19-27), looked up
  with `findArchiveByName` (RL fs/Index.java:133-143). Values: p11_full = -342013218,
  p12_full = -313384067, b12_full = 1057075019, q8_full = -1097177625
  (RL resources/djb2.properties:23,1206,706,94; recomputed and matched).
- **Groups with one file:** the decompressed container is the file itself
  (RL fs/ArchiveFiles.java:78-83). All font groups have one file.
- **Sprite group** (RL definitions/loaders/SpriteLoader.java:36-180):
  - Footer, read from the end:
    1. `count u16` at `len-2`.
    2. At `len-7-8*count`: `maxW u16, maxH u16, paletteLen-1 u8`.
    3. Then `offsetX[count]`, `offsetY[count]`, `width[count]`, `height[count]`, all u16.
  - Palette: at `len-7-8*count-3*(paletteLen-1)`, 24-bit RGB entries starting at index 1.
    Index 0 is transparent, and a stored 0 means black (1).
  - Pixels from offset 0: each frame has `flags u8` (bit0 = column-major, bit1 = alpha plane),
    then `w*h` palette indices in that order, then an optional alpha plane in the same order.
    Any index other than 0 is opaque.
- **Metrics** (index 13): 257 bytes = 256 advances (u8) + ascent (u8)
  (RL definitions/loaders/FontLoader.java:36-47).
- **Values measured on this PC:**

  | Font | Group | Frames | Metric bytes | Ascent | Advance of `A` |
  |---|---|---|---|---|---|
  | p11 | 494 | 256 | 257 | 10 | 7 |
  | p12 | 495 | 256 | 257 | 12 | 8 |
  | b12 | 496 | 256 | 257 | 12 | 9 |
  | q8 | 497 | 256 | 257 | 15 | 9 |

## 5. Rust ecosystem and the egui path

**Existing cache crates** (crates.io API, checked 2026-12-02):

| Crate | Version / date | Licence | Notes |
|---|---|---|---|
| `rs-cache` (jimvdl) + `rune-fs` | 0.9.0 / 2025-11-30 | MIT | Maintained. Reads OSRS JS5. Pulls in nom, memmap2, itertools, crc32fast and thiserror, and **memory-maps the whole dat2** (rune-fs src/lib.rs:51-56). No sprite or font loader: its OSRS definitions are only item, loc, map, npc and obj. Needs a file path, which the Android root case does not have. |
| `osrs-cache` (runecore) | 0.2.2 / 2022-02 | MIT | Stale. A wrapper over an old rs-cache. |
| `rs2-cache` (osrs-rs) | 0.3.0 / 2023-04 | MIT | Stale. |
| `rs3cache` | none | n/a | Not on crates.io. RS3-focused. |

**Recommendation: write a small reader (about 250 lines)** using the `bzip2` and `flate2` crates.
- It needs a few hundred lines in total: idx lookup, sector chain, container, reference-table
  name lookup, sprite decode and metrics (see §4).
- Put it behind a trait like `fn read(path, offset, len) -> Vec<u8>`. Desktop implements it with
  `std::fs::File` (seek + read). Android implements it with root
  `su --mount-master -c "dd if=… bs=520 skip=S count=K"`, or one `cat` of the small idx files,
  through the existing `rootfs.rs` `su()` helper.
- It never needs to mmap or copy the 270-420 MB dat2.

**Getting glyphs into egui.** eframe/epaint 0.35 rasterizes TTF/OTF through `skrifa` +
`vello_cpu` (epaint 0.35.0 deps on crates.io) and loads font bytes with
`FontData::from_owned(Vec<u8>)` (epaint src/text/fonts.rs:139).
- **(a) Generate a TTF at runtime: recommended.**
  - Port SG's bitmapFont.ts (MIT, about 370 lines, no dependencies) to Rust, keeping the MIT
    notice.
  - Output is a few KB per font. It runs once at startup in under a millisecond.
  - Every egui widget (Label, Button, TextEdit, menus) then uses the font through
    `FontDefinitions`/`FontFamily::Name("rs-p12")`. Fallback chains work without extra code:
    append the OFL pixel font and the sans after it in the family list.
  - `write-fonts` (fontations, MIT/Apache, 0.56.0) would also work but is a heavy dependency
    for 11 simple tables. Hand-rolling them, as SG does, is simpler.
- **(b) Glyph atlas plus a custom painter: not recommended.** It renders pixel-exact, but no
  stock widget can use it: no TextEdit, no selection, no layout or wrapping, and we would
  re-implement galleys.
- **(c) Load a pre-made TTF from disk:** this is just (a) with a file cache.
- **Pixel-crispness caveat for (a):**
  - epaint bins glyphs into 4 subpixel x-offsets (epaint src/text/font.rs:97-114) and has an
    optional skrifa hinting path (font.rs:203-254, `FontTweak::hinting`).
  - For crisp output, use font sizes where 1 font unit = 1 physical pixel, i.e.
    `size_pt = 16 / pixels_per_point × k` for integer k, with integer `pixels_per_point`.
  - Disable hinting for these faces (`FontTweak { hinting: Some(false) }`).
  - At fractional DPI (for example 1.25× on Windows), expect slight softening. That is
    acceptable, or round the pixels-per-point value.

## 6. Risks

1. **Game updates change ids.** Look groups up by djb2 name in each index's reference table, not
   by 494-497. Check the result: 256 frames and 257 metric bytes (same check as SG
   generateFonts.ts:95-97); otherwise use the fallback fonts. Key any on-disk TTF cache by the
   reference-table CRC and revision of both groups.
2. **XTEA:** fonts and sprites are **not encrypted**. RuneLite passes keys only for map loc
   groups `l{x}_{y}` (RL region/RegionLoader.java:125-137). SG's pinned cache has no keys
   (pinnedCache.ts:36-37,49). The data decoded here with no keys (§4).
3. **File locking while the game runs:**
   - Not tested live: no client was running during the check.
   - Rust `File::open` on Windows uses the default share mode READ|WRITE|DELETE (std
     `OpenOptionsExt::share_mode` docs). RuneLite opens with `RandomAccessFile "rw"`
     (RL DataFile.java:46, IndexFile.java:54), which Java opens with shared read/write, so a
     read-only open should not conflict.
   - The real risk is a **torn read** while the client writes an update. Mitigations:
     - Validate every sector header.
     - Check the container length and the ref-table CRC (RL fs/Archive.java:88-92).
     - Retry once, then fall back.
   - Never open these files for writing.
4. **Android readability:**
   - Both candidate paths need root on Android 11+: `/data/user/N` is private to the app, and
     `Android/data` is blocked to other apps.
   - Use `su --mount-master` as the app already does. `/sdcard` views differ per mount namespace,
     and the `--mount-master` flag is what lets the app see them.
   - The internal path is unconfirmed until probed on the device.
   - Reads go through a shell, so keep them small: idx entries plus about 25-35 sectors per font
     group, plus the index-8 reference table (8,829 groups, roughly 100 KB compressed).
5. **Legal/ToS:** Jagex's terms forbid reverse-engineering the client. Reading the cache format
   is the well-trodden RuneLite/OpenRS2 path, but **redistributing glyphs** would be the clear
   violation. Generating them on the user's machine from their own install, and never
   uploading or bundling them, matches SG's approach.
6. **No kerning and CP-1252 only:** OSRS fonts have no kerning (§1). Characters outside CP-1252
   fall through to the fallback fonts. Configure the font family chain so that happens.
