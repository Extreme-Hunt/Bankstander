// Ported from Scim.GG `scripts/assets/bitmapFont.ts` and the per-face details of
// `scripts/assets/generateFonts.ts` (https://github.com/scimgg/scimgg), under this licence:
//
// MIT License
//
// Copyright (c) 2026 Scim.GG contributors
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Writes a TrueType font whose glyphs are pixel bitmaps: one font unit is one pixel, and
//! each glyph is a set of axis-aligned rectangles, so at a 16px font size (a 16-unit em)
//! every edge falls on a pixel boundary and the face renders as the bitmap it was built
//! from.
//!
//! Only the tables a rasterizer needs are written (head, hhea, maxp, OS/2, hmtx, cmap,
//! loca, glyf, name, post, gasp). There are no hints: `gasp` says not to grid-fit.

use crate::{format_err, Face, FontError, Glyph, Metrics};

/// One font unit per pixel; a 16-pixel em.
pub const UNITS_PER_EM: u16 = 16;

/// The largest glyph width or height accepted (the real fonts' glyphs are under 20).
pub const MAX_GLYPH: u32 = 64;

/// 2026-11-18T00:00:00Z in seconds since 1904-01-01, the epoch TrueType dates count from.
/// A fixed date keeps every build byte-identical.
const FIXED_DATE: u32 = 2_082_844_800 + 1_794_960_000;

const COPYRIGHT: &str =
    "Glyphs from the Old School RuneScape game cache, (c) Jagex Ltd. Generated locally by bankstander.";

/// CP-1252 bytes 0x80-0x9f; every other byte is the Latin-1 code point of the same value.
/// 0 marks a byte with no character, or none the face maps: the cache's glyph at 0x85 is
/// not an ellipsis, so U+2026 is left out and text falls back to a font that has one.
const CP1252_HIGH: [u32; 32] = [
    0x20ac, 0, 0x201a, 0x0192, 0x201e, 0, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017d,
    0, 0, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0,
    0x017e, 0x0178,
];

pub fn cp1252_to_unicode(byte: u8) -> u32 {
    match byte {
        0x80..=0x9f => CP1252_HIGH[(byte - 0x80) as usize],
        b => b as u32,
    }
}

/// A glyph placed against the baseline, in pixels (= font units).
struct Bitmap {
    code_point: u32,
    advance: u16,
    /// Columns from the pen position to the bitmap's left edge.
    left: i32,
    /// Rows from the baseline up to the bitmap's top edge.
    top: i32,
    width: usize,
    height: usize,
    /// Row-major, `width * height`.
    ink: Vec<bool>,
}

/// Font-wide values (the TS `BitmapFontMetrics`).
struct FontInfo<'a> {
    family: &'a str,
    post_script_name: &'a str,
    copyright: &'a str,
    units_per_em: u16,
    ascender: i32,
    /// Positive: pixels below the baseline.
    descender: i32,
    /// OS/2 typographic ascender, when it differs from `ascender`.
    typo_ascender: Option<i32>,
    /// `gasp` behaviour flags for every size (0: no grid-fitting or smoothing hints).
    gasp_flags: u16,
    /// OS/2 fsSelection; bit 7 makes Windows use the typographic metrics.
    fs_selection: u16,
}

/// Builds the TTF of `face` from its 256 frames (one per CP-1252 byte) and metrics.
/// Placement: `left = offset_x`, `top = ascent - offset_y`. Blank frames are left out,
/// except space and no-break space; no-break space takes the space's advance when its
/// own is 0 (generateFonts.ts).
pub fn build_ttf(face: Face, glyphs: &[Glyph], m: &Metrics) -> Result<Vec<u8>, FontError> {
    if glyphs.len() != 256 {
        return Err(format_err(format!("{}: {} glyphs, expected 256", face.name(), glyphs.len())));
    }
    let ascent = m.ascent as i32;
    let mut bitmaps = Vec::new();
    for byte in 32..=255u8 {
        let code_point = cp1252_to_unicode(byte);
        let g = &glyphs[byte as usize];
        // Bounds from untrusted data: glyphs are a few pixels, and every outline
        // coordinate must fit the i16 the glyf table stores.
        if g.width > MAX_GLYPH || g.height > MAX_GLYPH {
            return Err(format_err(format!("{}: glyph {byte} is {}x{}, over {MAX_GLYPH}", face.name(), g.width, g.height)));
        }
        if g.lit.len() != (g.width * g.height) as usize {
            return Err(format_err(format!("{}: glyph {byte} has the wrong pixel count", face.name())));
        }
        let top = ascent as i64 - g.offset_y as i64;
        let x = g.offset_x as i64;
        let edges = [x, x + g.width as i64, top, top - g.height as i64];
        if edges.iter().any(|&v| i16::try_from(v).is_err()) {
            return Err(format_err(format!("{}: glyph {byte} lies outside the i16 coordinate range", face.name())));
        }
        let top = top as i32;
        let inked = g.width > 0 && g.height > 0;
        if code_point == 0 || (!inked && byte != 32 && byte != 160) {
            continue;
        }
        let advance = if byte == 160 && m.advances[160] == 0 { m.advances[32] } else { m.advances[byte as usize] };
        bitmaps.push(Bitmap {
            code_point,
            advance: advance as u16,
            left: g.offset_x,
            top,
            width: g.width as usize,
            height: g.height as usize,
            ink: g.lit.clone(),
        });
    }
    let descender = bitmaps.iter().filter(|b| b.height > 0).map(|b| b.height as i32 - b.top).max().unwrap_or(0).max(0);
    let info = FontInfo {
        family: face.family(),
        post_script_name: face.file_stem(),
        copyright: COPYRIGHT,
        units_per_em: UNITS_PER_EM,
        ascender: ascent,
        descender,
        typo_ascender: None,
        gasp_flags: 0,
        fs_selection: 0xc0,
    };
    Ok(write_bitmap_font(&info, bitmaps))
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

/// Inked runs of each row, merged downward while the run below spans the same columns.
fn glyph_rects(g: &Bitmap) -> Vec<Rect> {
    let mut done = Vec::new();
    let mut open: Vec<Rect> = Vec::new();
    for row in 0..g.height {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for x in 0..g.width {
            if !g.ink[row * g.width + x] {
                continue;
            }
            match runs.last_mut() {
                Some(last) if last.1 == x => last.1 = x + 1,
                _ => runs.push((x, x + 1)),
            }
        }
        // Font units: y grows upward from the baseline; this row spans [top - row - 1, top - row].
        let y_top = g.top - row as i32;
        let mut next = Vec::new();
        let mut kept = vec![false; open.len()];
        for (a, b) in runs {
            let (x0, x1) = (g.left + a as i32, g.left + b as i32);
            match open.iter().position(|r| r.x0 == x0 && r.x1 == x1 && r.y0 == y_top) {
                Some(i) => {
                    kept[i] = true;
                    next.push(Rect { y0: y_top - 1, ..open[i] });
                }
                None => next.push(Rect { x0, x1, y0: y_top - 1, y1: y_top }),
            }
        }
        done.extend(open.iter().zip(kept).filter(|(_, k)| !k).map(|(r, _)| *r));
        open = next;
    }
    done.extend(open);
    done
}

/// Big-endian table writer.
#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn i16(&mut self, v: i32) -> &mut Self {
        self.u16(v as i16 as u16)
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn tag(&mut self, s: &str) -> &mut Self {
        self.0.extend(s.as_bytes());
        self
    }
    fn zeros(&mut self, n: usize) -> &mut Self {
        self.0.resize(self.0.len() + n, 0);
        self
    }
    fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend(b);
        self
    }
    fn pad4(&mut self) -> &mut Self {
        while !self.0.len().is_multiple_of(4) {
            self.0.push(0);
        }
        self
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn done(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}

/// The sum of the big-endian u32 words, the last one zero-padded.
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        sum.wrapping_add(u32::from_be_bytes(w))
    })
}

fn utf16be(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

fn write_bitmap_font(info: &FontInfo, mut glyphs: Vec<Bitmap>) -> Vec<u8> {
    glyphs.sort_by_key(|g| g.code_point);
    let sorted = glyphs;
    // Glyph 0 is .notdef: an empty box, never mapped.
    let notdef_advance = sorted.iter().find(|g| g.code_point == 32).map_or(4, |g| g.advance);
    let outlines: Vec<Vec<Rect>> = std::iter::once(Vec::new()).chain(sorted.iter().map(glyph_rects)).collect();
    let advances: Vec<u16> = std::iter::once(notdef_advance).chain(sorted.iter().map(|g| g.advance)).collect();
    let num_glyphs = outlines.len() as u16;

    // glyf + loca
    let mut glyf = Writer::default();
    let mut loca = Vec::new();
    let (mut bx_min, mut by_min, mut bx_max, mut by_max) = (0, 0, 0, 0);
    let mut lsbs = Vec::new();
    let mut max_points = 0;
    let mut max_contours = 0;
    for rects in &outlines {
        loca.push(glyf.len() as u32);
        if rects.is_empty() {
            lsbs.push(0);
            continue;
        }
        let x_min = rects.iter().map(|r| r.x0).min().unwrap();
        let y_min = rects.iter().map(|r| r.y0).min().unwrap();
        let x_max = rects.iter().map(|r| r.x1).max().unwrap();
        let y_max = rects.iter().map(|r| r.y1).max().unwrap();
        bx_min = bx_min.min(x_min);
        by_min = by_min.min(y_min);
        bx_max = bx_max.max(x_max);
        by_max = by_max.max(y_max);
        lsbs.push(x_min);
        max_points = max_points.max(rects.len() * 4);
        max_contours = max_contours.max(rects.len());
        glyf.i16(rects.len() as i32).i16(x_min).i16(y_min).i16(x_max).i16(y_max);
        for i in 0..rects.len() {
            glyf.u16((i * 4 + 3) as u16);
        }
        glyf.u16(0); // no instructions
        // Every point on-curve, coordinates as 16-bit deltas. Clockwise (y up): an outer contour.
        let points: Vec<(i32, i32)> =
            rects.iter().flat_map(|r| [(r.x0, r.y0), (r.x0, r.y1), (r.x1, r.y1), (r.x1, r.y0)]).collect();
        for _ in &points {
            glyf.u8(0x01);
        }
        let mut px = 0;
        for &(x, _) in &points {
            glyf.i16(x - px);
            px = x;
        }
        let mut py = 0;
        for &(_, y) in &points {
            glyf.i16(y - py);
            py = y;
        }
        glyf.pad4();
    }
    loca.push(glyf.len() as u32);

    let mut loca_table = Writer::default();
    for offset in loca {
        loca_table.u32(offset);
    }

    let mut hmtx = Writer::default();
    for (i, &advance) in advances.iter().enumerate() {
        hmtx.u16(advance).i16(lsbs[i]);
    }

    let advance_max = advances.iter().copied().max().unwrap_or(0);
    let inked: Vec<usize> = (0..outlines.len()).filter(|&i| !outlines[i].is_empty()).collect();
    let right = |i: usize| outlines[i].iter().map(|r| r.x1).max().unwrap();
    let min_lsb = inked.iter().map(|&i| lsbs[i]).fold(0, i32::min);
    let min_rsb = inked.iter().map(|&i| advances[i] as i32 - right(i)).fold(0, i32::min);
    let x_max_extent = inked.iter().map(|&i| right(i)).fold(0, i32::max);

    let mut head = Writer::default();
    head.u32(0x0001_0000)
        .u32((crate::BUILD_VERSION as u32) << 16) // fontRevision: the build
        .u32(0) // checkSumAdjustment, patched below
        .u32(0x5f0f_3cf5)
        .u16(0x000b) // baseline at y=0, lsb at x=0, integer ppem
        .u16(info.units_per_em)
        // created, modified
        .u32(0)
        .u32(FIXED_DATE)
        .u32(0)
        .u32(FIXED_DATE)
        .i16(bx_min)
        .i16(by_min)
        .i16(bx_max)
        .i16(by_max)
        .u16(0) // macStyle
        .u16(8) // lowestRecPPEM
        .i16(2)
        .i16(1) // long loca
        .i16(0);

    let mut hhea = Writer::default();
    hhea.u32(0x0001_0000)
        .i16(info.ascender)
        .i16(-info.descender)
        .i16(0)
        .u16(advance_max)
        .i16(min_lsb)
        .i16(min_rsb)
        .i16(x_max_extent)
        .i16(1)
        .i16(0)
        .i16(0)
        .zeros(8)
        .i16(0)
        .u16(num_glyphs);

    let mut maxp = Writer::default();
    maxp.u32(0x0001_0000)
        .u16(num_glyphs)
        .u16(max_points as u16)
        .u16(max_contours as u16)
        .u16(0)
        .u16(0)
        .u16(2)
        .zeros(16);

    let code_points: Vec<u32> = sorted.iter().map(|g| g.code_point).collect();
    let inked_advances: Vec<u32> = advances[1..].iter().filter(|&&a| a > 0).map(|&a| a as u32).collect();
    let avg = inked_advances.iter().sum::<u32>() as f64 / inked_advances.len().max(1) as f64;
    let mut os2 = Writer::default();
    os2.u16(4)
        .i16((avg + 0.5).floor() as i32) // JS Math.round
        .u16(400)
        .u16(5)
        .u16(0) // fsType: installable
        .zeros(22) // sub/superscript sizes and offsets, strikeout, family class
        .zeros(10) // panose
        .u32(if code_points.iter().any(|c| (0x80..=0xff).contains(c)) { 0b11 } else { 0b1 }) // Basic Latin, Latin-1 Supplement
        .zeros(12)
        .tag("NONE")
        .u16(info.fs_selection)
        .u16(code_points.iter().copied().min().unwrap_or(0) as u16)
        .u16(code_points.iter().copied().max().unwrap_or(0).min(0xffff) as u16)
        .i16(info.typo_ascender.unwrap_or(info.ascender))
        .i16(-info.descender)
        .i16(0)
        .u16(info.ascender as u16)
        .u16(info.descender as u16)
        .u32(1) // code page 1252
        .u32(0)
        .zeros(4) // x-height, cap height
        .u16(0)
        .u16(32)
        .u16(1);

    // cmap: one format-4 subtable for Unicode BMP (0,3) and Windows Unicode (3,1). Glyph ids
    // follow code-point order, so a run of consecutive code points is one segment with a
    // constant delta.
    struct Segment {
        start: u32,
        end: u32,
        delta: u32,
    }
    let mut segments: Vec<Segment> = Vec::new();
    for (i, &cp) in code_points.iter().enumerate() {
        let gid = i as u32 + 1;
        match segments.last_mut() {
            Some(last) if last.end + 1 == cp && (last.delta + cp) % 0x10000 == gid => last.end = cp,
            _ => segments.push(Segment { start: cp, end: cp, delta: (gid + 0x10000 - cp) % 0x10000 }),
        }
    }
    segments.push(Segment { start: 0xffff, end: 0xffff, delta: 1 });
    let n = segments.len() as u16;
    let seg_x2 = n * 2;
    let search_range = 2 * (1u16 << n.ilog2());
    let mut format4 = Writer::default();
    format4
        .u16(4)
        .u16(16 + n * 8)
        .u16(0)
        .u16(seg_x2)
        .u16(search_range)
        .u16((search_range / 2).ilog2() as u16)
        .u16(seg_x2 - search_range);
    for s in &segments {
        format4.u16(s.end as u16);
    }
    format4.u16(0);
    for s in &segments {
        format4.u16(s.start as u16);
    }
    for s in &segments {
        format4.u16(s.delta as u16);
    }
    for _ in &segments {
        format4.u16(0);
    }
    let mut cmap = Writer::default();
    cmap.u16(0).u16(2).u16(0).u16(3).u32(20).u16(3).u16(1).u32(20).bytes(&format4.done());

    let version = format!("Version {}.0", crate::BUILD_VERSION);
    let names: [(u16, &str); 7] = [
        (0, info.copyright),
        (1, info.family),
        (2, "Regular"),
        (3, info.post_script_name),
        (4, info.family),
        (5, &version),
        (6, info.post_script_name),
    ];
    let encoded: Vec<(u16, Vec<u8>)> = names.iter().map(|&(id, text)| (id, utf16be(text))).collect();
    let mut name = Writer::default();
    name.u16(0).u16(encoded.len() as u16).u16(6 + encoded.len() as u16 * 12);
    let mut string_offset = 0u16;
    for (id, bytes) in &encoded {
        name.u16(3).u16(1).u16(0x409).u16(*id).u16(bytes.len() as u16).u16(string_offset);
        string_offset += bytes.len() as u16;
    }
    for (_, bytes) in &encoded {
        name.bytes(bytes);
    }

    let mut post = Writer::default();
    post.u32(0x0003_0000).u32(0).i16(-1).i16(1).u32(0).zeros(16);

    let mut gasp = Writer::default();
    gasp.u16(1).u16(1).u16(0xffff).u16(info.gasp_flags);

    // Sorted by tag ('OS/2' sorts first: uppercase before lowercase).
    let tables: [(&str, Vec<u8>); 11] = [
        ("OS/2", os2.done()),
        ("cmap", cmap.done()),
        ("gasp", gasp.done()),
        ("glyf", glyf.done()),
        ("head", head.done()),
        ("hhea", hhea.done()),
        ("hmtx", hmtx.done()),
        ("loca", loca_table.done()),
        ("maxp", maxp.done()),
        ("name", name.done()),
        ("post", post.done()),
    ];
    let num_tables = tables.len() as u16;
    let table_search_range = 16 * (1u16 << num_tables.ilog2());
    let mut font = Writer::default();
    font.u32(0x0001_0000)
        .u16(num_tables)
        .u16(table_search_range)
        .u16((table_search_range / 16).ilog2() as u16)
        .u16(num_tables * 16 - table_search_range);
    let mut offset = 12 + num_tables as usize * 16;
    let mut head_offset = 0;
    for (tag, data) in &tables {
        font.tag(tag).u32(checksum(data)).u32(offset as u32).u32(data.len() as u32);
        if *tag == "head" {
            head_offset = offset;
        }
        offset += data.len().div_ceil(4) * 4;
    }
    for (_, data) in &tables {
        font.bytes(data).pad4();
    }
    let mut bytes = font.done();
    let adjustment = 0xb1b0_afbau32.wrapping_sub(checksum(&bytes));
    bytes[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    bytes
}

/// A cheap structural check of a saved font: the sfnt header, every table inside the
/// file, and the tables a rasterizer needs present. (Not a full parse.)
pub(crate) fn looks_valid(b: &[u8]) -> bool {
    let u16_at = |at: usize| b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize);
    let u32_at = |at: usize| b.get(at..at + 4).map(|s| u32::from_be_bytes(s.try_into().unwrap()) as usize);
    if u32_at(0) != Some(0x0001_0000) {
        return false;
    }
    let Some(n) = u16_at(4) else { return false };
    let mut found = 0;
    for i in 0..n {
        let rec = 12 + i * 16;
        let (Some(tag), Some(off), Some(len)) = (b.get(rec..rec + 4), u32_at(rec + 8), u32_at(rec + 12)) else {
            return false;
        };
        if off.checked_add(len).is_none_or(|end| end > b.len()) {
            return false;
        }
        if [&b"cmap"[..], b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp"].contains(&tag) {
            found += 1;
        }
    }
    found == 7
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_glyphs;
    use skrifa::MetadataProvider;

    #[test]
    fn build_ttf_parses_and_maps_cp1252() {
        let (glyphs, m) = sample_glyphs();
        let ttf = build_ttf(Face::Bold12, &glyphs, &m).unwrap();
        let f = skrifa::FontRef::new(&ttf).unwrap();
        let unscaled = skrifa::instance::Size::unscaled();
        let metrics = f.metrics(unscaled, skrifa::instance::LocationRef::default());
        assert_eq!(metrics.units_per_em, 16, "one unit per pixel, 16px em");
        let cmap = f.charmap();
        let a = cmap.map('A').expect("A mapped");
        let glyphs_m = f.glyph_metrics(unscaled, skrifa::instance::LocationRef::default());
        assert_eq!(glyphs_m.advance_width(a), Some(7.0));
        let bb = glyphs_m.bounds(a).unwrap();
        // 'A' is 2x2 at offset (0, 2) under ascent 10: its top is 8 above the baseline.
        assert_eq!((bb.x_min, bb.y_min, bb.x_max, bb.y_max), (0.0, 6.0, 2.0, 8.0));
        assert!(cmap.map('€').is_some(), "cp1252 0x80");
        assert!(cmap.map('Ÿ').is_some(), "cp1252 0x9f");
        assert!(cmap.map('é').is_some(), "Latin-1");
        assert!(cmap.map('\u{1}').is_none(), "control bytes are unmapped");
        assert!(cmap.map('\u{81}').is_none(), "cp1252 hole");
        assert_eq!(metrics.ascent, 10.0);
        assert!(looks_valid(&ttf));
        assert!(!looks_valid(&ttf[..40]));
        let name = f.localized_strings(skrifa::string::StringId::FAMILY_NAME).english_or_first().unwrap();
        assert_eq!(name.chars().collect::<String>(), "RuneScape Bold 12");
        assert!(build_ttf(Face::Bold12, &glyphs[..255], &m).is_err(), "255 glyphs");
    }

    /// The cache's glyph at CP-1252 0x85 is not an ellipsis: the face leaves U+2026 out,
    /// so text falls back to a font that has one.
    #[test]
    fn build_ttf_has_no_ellipsis() {
        let (glyphs, m) = sample_glyphs();
        for face in Face::ALL {
            let ttf = build_ttf(face, &glyphs, &m).unwrap();
            let f = skrifa::FontRef::new(&ttf).unwrap();
            assert!(f.charmap().map('\u{2026}').is_none(), "{face:?}");
            assert!(f.charmap().map('\u{2020}').is_some(), "{face:?}: its neighbour 0x86 stays");
        }
    }

    /// A built face says it is of the current build (see [`crate::is_current`]).
    #[test]
    fn build_ttf_is_current() {
        let ttf = crate::testutil::sample_ttf();
        assert_eq!(crate::build_version(&ttf), Some(crate::BUILD_VERSION));
        assert!(crate::is_current(&ttf));
    }

    #[test]
    fn checksum_adjustment_makes_the_whole_font_sum_to_the_magic() {
        let (glyphs, m) = sample_glyphs();
        let ttf = build_ttf(Face::Plain11, &glyphs, &m).unwrap();
        assert_eq!(checksum(&ttf), 0xb1b0_afba);
        assert_eq!(ttf, build_ttf(Face::Plain11, &glyphs, &m).unwrap(), "byte-identical runs");
    }

    #[test]
    fn build_ttf_rejects_oversized_or_out_of_range_glyphs() {
        let (glyphs, m) = sample_glyphs();
        let mut wide = glyphs.clone();
        wide[0x42] = Glyph { offset_x: 0, offset_y: 0, width: 65, height: 1, lit: vec![true; 65] };
        assert!(build_ttf(Face::Plain12, &wide, &m).is_err(), "width 65");
        let mut tall = glyphs.clone();
        tall[0x42] = Glyph { offset_x: 0, offset_y: 0, width: 1, height: 65, lit: vec![true; 65] };
        assert!(build_ttf(Face::Plain12, &tall, &m).is_err(), "height 65");
        let mut max = glyphs.clone();
        max[0x42] = Glyph { offset_x: 0, offset_y: 0, width: 64, height: 64, lit: vec![true; 64 * 64] };
        assert!(build_ttf(Face::Plain12, &max, &m).is_ok(), "64x64 is allowed");
        let mut far = glyphs.clone();
        far[0x42].offset_x = 40_000;
        assert!(build_ttf(Face::Plain12, &far, &m).is_err(), "x past i16");
        let mut low = glyphs;
        low[0x42].offset_y = 40_000;
        assert!(build_ttf(Face::Plain12, &low, &m).is_err(), "y past i16");
    }

    #[test]
    fn rects_merge_downward_runs() {
        // A 3x3 "T": the top bar is one rect, the stem two rows merged.
        let ink = vec![true, true, true, false, true, false, false, true, false];
        let g = Bitmap { code_point: 0x54, advance: 3, left: 0, top: 3, width: 3, height: 3, ink };
        let r = glyph_rects(&g);
        assert_eq!(r, vec![Rect { x0: 0, y0: 2, x1: 3, y1: 3 }, Rect { x0: 1, y0: 0, x1: 2, y1: 2 }]);
    }
}
