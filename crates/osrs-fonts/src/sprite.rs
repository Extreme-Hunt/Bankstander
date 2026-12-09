//! A font's two groups: the glyph frames (an index-8 sprite group, RuneLite
//! `definitions/loaders/SpriteLoader.java`, BSD-2-Clause) and the metrics (index 13,
//! `FontLoader.java`: 256 advances, then the ascent). RuneLite's notice is in
//! osrs-js5/src/lib.rs and THIRD-PARTY-NOTICES.txt.

use crate::{format_err, FontError};

/// One glyph frame. Offsets are from the pen: `x` right, `y` down from the ascent line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    pub offset_x: i32,
    pub offset_y: i32,
    pub width: u32,
    pub height: u32,
    /// Row-major, `width * height`.
    pub lit: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metrics {
    pub advances: [u8; 256],
    pub ascent: u8,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

/// The frames of a sprite group. The footer, read from the end, holds the frame count,
/// the palette and per-frame offsets and sizes; the pixels start at offset 0. Each frame
/// is a flags byte (bit 0 column-major, bit 1 alpha plane), then its palette indices,
/// then the optional alpha plane. Index 0 is transparent (unless the alpha says otherwise).
pub fn decode_sprites(b: &[u8]) -> Result<Vec<Glyph>, FontError> {
    let short = || format_err("sprite group is truncated");
    if b.len() < 2 {
        return Err(short());
    }
    let count = u16_at(b, b.len() - 2) as usize;
    let footer = b.len().checked_sub(7 + 8 * count).ok_or_else(short)?;
    let palette_len = b[footer + 4] as usize + 1;
    let fields = footer + 5;
    let field = |n: usize, i: usize| u16_at(b, fields + (n * count + i) * 2);
    // The pixels must end before the palette does.
    let pixels_end = footer.checked_sub((palette_len - 1) * 3).ok_or_else(short)?;

    let mut out = Vec::with_capacity(count);
    let mut rest = &b[..pixels_end];
    let mut take = |n: usize| -> Result<&[u8], FontError> {
        let (head, tail) = rest.split_at_checked(n).ok_or_else(short)?;
        rest = tail;
        Ok(head)
    };
    for i in 0..count {
        let (w, h) = (field(2, i) as usize, field(3, i) as usize);
        let n = w * h;
        let flags = take(1)?[0];
        let mut plane = || -> Result<Vec<u8>, FontError> {
            let raw = take(n)?;
            if flags & 1 == 0 {
                return Ok(raw.to_vec());
            }
            // Column-major: stored x outer, y inner.
            let mut rows = vec![0; n];
            for x in 0..w {
                for y in 0..h {
                    rows[x + y * w] = raw[x * h + y];
                }
            }
            Ok(rows)
        };
        let indices = plane()?;
        let alpha = if flags & 2 != 0 { Some(plane()?) } else { None };
        let lit = (0..n).map(|j| indices[j] != 0 || alpha.as_ref().is_some_and(|a| a[j] != 0)).collect();
        out.push(Glyph {
            offset_x: field(0, i) as i32,
            offset_y: field(1, i) as i32,
            width: w as u32,
            height: h as u32,
            lit,
        });
    }
    Ok(out)
}

/// The 257-byte metrics file: 256 advances, then the ascent.
pub fn parse_metrics(b: &[u8]) -> Result<Metrics, FontError> {
    if b.len() != 257 {
        return Err(format_err(format!("font metrics are {} bytes, expected 257", b.len())));
    }
    Ok(Metrics { advances: b[..256].try_into().unwrap(), ascent: b[256] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{sprites, Frame};

    #[test]
    fn decode_sprites_row_and_column_major() {
        let g = sprites(&[
            Frame { flags: 0, x: 1, y: 2, w: 2, h: 1, indices: vec![1, 0] },
            Frame { flags: 1, x: 0, y: 3, w: 1, h: 2, indices: vec![0, 1] },
            // Column-major 2x2: stored by column, read back by row.
            Frame { flags: 1, x: 0, y: 0, w: 2, h: 2, indices: vec![1, 0, 1, 1] },
            Frame { flags: 0, x: 0, y: 0, w: 0, h: 0, indices: vec![] },
        ]);
        let f = decode_sprites(&g).unwrap();
        assert_eq!(f.len(), 4);
        assert_eq!(f[0], Glyph { offset_x: 1, offset_y: 2, width: 2, height: 1, lit: vec![true, false] });
        assert_eq!(f[1], Glyph { offset_x: 0, offset_y: 3, width: 1, height: 2, lit: vec![false, true] });
        assert_eq!(f[2].lit, vec![true, true, false, true]);
        assert_eq!(f[3].lit, Vec::<bool>::new());
        assert!(decode_sprites(&g[1..]).is_err(), "truncated pixels");
        assert!(decode_sprites(&[0]).is_err(), "too short for a footer");
    }

    #[test]
    fn parse_metrics_requires_257_bytes() {
        let mut b = vec![4u8; 257];
        b[65] = 7;
        b[256] = 12;
        let m = parse_metrics(&b).unwrap();
        assert_eq!(m.advances[65], 7);
        assert_eq!(m.advances[0], 4);
        assert_eq!(m.ascent, 12);
        assert!(parse_metrics(&b[..256]).is_err());
        b.push(0);
        assert!(parse_metrics(&b).is_err());
    }
}
