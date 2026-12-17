//! The font group decoders, the TTF build and the saved-font checks never panic on bad
//! bytes (FNS-1): seeded mutations of a synthetic 256-glyph sprite group, its metrics
//! and a built TTF (see osrs-mutate; `OSRS_MUTATIONS=<n>` runs longer).

use osrs_mutate::assert_no_panic;

use crate::testutil::{sample_ttf, sprites, Frame};
use crate::{build_face, build_version, decode_sprites, font_parses, is_current, parse_metrics, Face};

/// 256 glyphs of a few pixels each, row- and column-major.
fn sprite_group() -> Vec<u8> {
    let frames: Vec<Frame> = (0..256u16)
        .map(|i| {
            let (w, h) = (1 + i % 3, 1 + i % 2);
            Frame { flags: (i % 2) as u8, x: i % 4, y: 1, w, h, indices: vec![1; usize::from(w * h)] }
        })
        .collect();
    sprites(&frames)
}

fn metrics() -> Vec<u8> {
    let mut m: Vec<u8> = (0..256).map(|i| 3 + (i % 5) as u8).collect();
    m.push(10);
    m
}

#[test]
fn no_panic_sprites_and_metrics() {
    let (s, m) = (sprite_group(), metrics());
    build_face(Face::Plain12, &s, &m).expect("the seeds build");
    assert_no_panic("decode_sprites", &[&s], |b| drop(decode_sprites(b)));
    assert_no_panic("parse_metrics", &[&m], |b| drop(parse_metrics(b)));
    assert_no_panic("build_face", &[&s], |b| drop(build_face(Face::Plain12, b, &m)));
}

#[test]
fn no_panic_saved_fonts() {
    let ttf = sample_ttf();
    assert_no_panic("saved font checks", &[&ttf], |b| {
        let _ = (font_parses(b), build_version(b), is_current(b));
    });
}
