//! Tiny encoders for synthetic test inputs. No Jagex data is used in tests.

use crate::{build_ttf, Face, Glyph, Metrics};

/// One sprite frame: flags (bit 0 = column-major), offsets, size and palette indices
/// in the stored order.
pub struct Frame {
    pub flags: u8,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub indices: Vec<u8>,
}

/// A sprite group with a one-colour palette, footer as RuneLite's SpriteLoader reads it.
pub fn sprites(frames: &[Frame]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in frames {
        out.push(f.flags);
        out.extend(&f.indices);
    }
    out.extend([0xff, 0xff, 0xff]); // palette entry 1
    let max_w = frames.iter().map(|f| f.w).max().unwrap_or(0);
    let max_h = frames.iter().map(|f| f.h).max().unwrap_or(0);
    out.extend(max_w.to_be_bytes());
    out.extend(max_h.to_be_bytes());
    out.push(1); // palette length - 1
    let fields: [fn(&Frame) -> u16; 4] = [|f| f.x, |f| f.y, |f| f.w, |f| f.h];
    for field in fields {
        for f in frames {
            out.extend(field(f).to_be_bytes());
        }
    }
    out.extend((frames.len() as u16).to_be_bytes());
    out
}

/// 256 glyphs, each one lit pixel at (1, 1) except 'A': a 2x2 block. Advance 5, 'A' 7.
pub fn sample_glyphs() -> (Vec<Glyph>, Metrics) {
    let glyphs = (0..256)
        .map(|b| {
            if b == 0x41 {
                Glyph { offset_x: 0, offset_y: 2, width: 2, height: 2, lit: vec![true; 4] }
            } else {
                Glyph { offset_x: 1, offset_y: 3, width: 1, height: 1, lit: vec![true] }
            }
        })
        .collect();
    let mut advances = [5u8; 256];
    advances[0x41] = 7;
    (glyphs, Metrics { advances, ascent: 10 })
}

pub fn sample_ttf() -> Vec<u8> {
    let (g, m) = sample_glyphs();
    build_ttf(Face::Plain12, &g, &m).unwrap()
}
