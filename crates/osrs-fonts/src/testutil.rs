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

/// [`sample_ttf`] as build 1 wrote it: its `head` fontRevision 1.0 (a face saved before
/// [`crate::BUILD_VERSION`] was raised).
pub fn old_ttf() -> Vec<u8> {
    ttf_of_build(1)
}

/// [`sample_ttf`] marked as built by build `version` (its `head` fontRevision).
pub fn ttf_of_build(version: u16) -> Vec<u8> {
    let mut ttf = sample_ttf();
    let n = u16::from_be_bytes([ttf[4], ttf[5]]) as usize;
    let head = (0..n).map(|i| 12 + i * 16).find(|&rec| &ttf[rec..rec + 4] == b"head").unwrap();
    let off = u32::from_be_bytes(ttf[head + 8..head + 12].try_into().unwrap()) as usize;
    ttf[off + 4..off + 8].copy_from_slice(&((version as u32) << 16).to_be_bytes());
    ttf
}
