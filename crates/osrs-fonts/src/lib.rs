//! The three RuneScape interface fonts the app's text uses (Plain 11, Plain 12, Bold 12),
//! built at run time from OpenRS2 cache groups.
//!
//! Each font is an index-8 sprite group of 256 glyph frames (one per CP-1252 byte) plus
//! an index-13 group holding 256 advances and the ascent. Both are found by the font's
//! name hash in the reference tables, downloaded per group, and turned into a small TTF.
//! No Jagex data is bundled: the TTFs exist only in the app's data folder.
//! Format reference: `docs/superpowers/specs/references/osrs-font-research.md` §4.

mod fetch;
mod sprite;
mod ttf;

use std::path::Path;

pub use fetch::fetch_fonts;
pub use osrs_js5::{decode_container, djb2, find_group, latest_cache_id};
pub use sprite::{decode_sprites, parse_metrics, Glyph, Metrics};
pub use ttf::build_ttf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Plain11,
    Plain12,
    Bold12,
}

impl Face {
    pub const ALL: [Face; 3] = [Face::Plain11, Face::Plain12, Face::Bold12];

    /// The cache name its groups are found by (djb2-hashed).
    pub fn name(self) -> &'static str {
        match self {
            Face::Plain11 => "p11_full",
            Face::Plain12 => "p12_full",
            Face::Bold12 => "b12_full",
        }
    }

    /// File stem and PostScript name.
    pub fn file_stem(self) -> &'static str {
        match self {
            Face::Plain11 => "RuneScape-Plain-11",
            Face::Plain12 => "RuneScape-Plain-12",
            Face::Bold12 => "RuneScape-Bold-12",
        }
    }

    /// Family name written into the font.
    pub fn family(self) -> &'static str {
        match self {
            Face::Plain11 => "RuneScape Plain 11",
            Face::Plain12 => "RuneScape Plain 12",
            Face::Bold12 => "RuneScape Bold 12",
        }
    }
}

/// A failed download or malformed data: the shared JS5 error.
pub type FontError = osrs_js5::Js5Error;

pub(crate) use osrs_js5::format_err;

/// Builds one face from its two decompressed groups (sprites from index 8, metrics from 13).
pub fn build_face(face: Face, sprites: &[u8], metrics: &[u8]) -> Result<Vec<u8>, FontError> {
    let glyphs = decode_sprites(sprites)?;
    let m = parse_metrics(metrics)?;
    build_ttf(face, &glyphs, &m)
}

/// Where `face` is saved in `dir`: `<file_stem>.ttf`. The app writes the faces (whole,
/// through its one atomic write); [`load_fonts`] reads them.
pub fn font_path(dir: &Path, face: Face) -> std::path::PathBuf {
    dir.join(format!("{}.ttf", face.file_stem()))
}

/// Whether `bytes` look like one of our fonts and egui's font parser (skrifa) accepts them.
pub fn font_parses(bytes: &[u8]) -> bool {
    ttf::looks_valid(bytes) && skrifa::FontRef::from_index(bytes, 0).is_ok()
}

/// The build of the fonts this crate writes, kept in each face's `head` fontRevision
/// (and its version string). Raise it when a change to [`build_ttf`] should reach fonts
/// already saved: the app rebuilds older ones by itself (see [`is_current`]).
/// 1: the first build. 2: no glyph at U+2026 (the cache's 0x85 is not an ellipsis).
pub const BUILD_VERSION: u16 = 2;

/// The build `bytes` were written by (the integer part of `head` fontRevision).
pub fn build_version(bytes: &[u8]) -> Option<u16> {
    use skrifa::raw::TableProvider;
    let head = skrifa::FontRef::new(bytes).ok()?.head().ok()?;
    u16::try_from(head.font_revision().to_bits() >> 16).ok()
}

/// Whether `bytes` are a face of the current build ([`BUILD_VERSION`]) or a newer one
/// (kept after a downgrade rather than rebuilt on every start).
pub fn is_current(bytes: &[u8]) -> bool {
    build_version(bytes).is_some_and(|v| v >= BUILD_VERSION)
}

/// The saved faces; any that is missing or does not parse is left out.
pub fn load_fonts(dir: &Path) -> Vec<(Face, Vec<u8>)> {
    Face::ALL
        .into_iter()
        .filter_map(|face| {
            let bytes = std::fs::read(font_path(dir, face)).ok()?;
            font_parses(&bytes).then_some((face, bytes))
        })
        .collect()
}

#[cfg(any(test, feature = "testing"))]
pub mod testutil;

#[cfg(test)]
mod no_panic_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The faces written as the app writes them (here without its atomic write).
    fn save_fonts(dir: &Path, fonts: &[(Face, Vec<u8>)]) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        fonts.iter().try_for_each(|(face, bytes)| std::fs::write(font_path(dir, *face), bytes))
    }

    #[test]
    fn save_then_load_skips_missing_and_broken() {
        let dir = std::env::temp_dir().join(format!("osrs-fonts-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ttf = testutil::sample_ttf();
        save_fonts(&dir, &[(Face::Plain12, ttf.clone()), (Face::Bold12, b"not a font".to_vec())]).unwrap();
        let loaded = load_fonts(&dir);
        assert_eq!(loaded, vec![(Face::Plain12, ttf)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_skips_truncated_font() {
        let dir = std::env::temp_dir().join(format!("osrs-fonts-trunc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ttf = testutil::sample_ttf();
        let cut = ttf[..ttf.len() / 2].to_vec();
        assert!(!font_parses(&cut));
        save_fonts(&dir, &[(Face::Plain11, ttf.clone()), (Face::Bold12, cut)]).unwrap();
        assert_eq!(load_fonts(&dir), vec![(Face::Plain11, ttf)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A face of an older build still loads (it is used until rebuilt), but is not current.
    #[test]
    fn old_build_loads_but_is_not_current() {
        let old = testutil::old_ttf();
        assert!(font_parses(&old));
        assert_eq!(build_version(&old), Some(1));
        assert!(!is_current(&old));
        assert!(!is_current(b"not a font"));
    }

    /// After a downgrade, a newer build's faces are kept, not rebuilt on every start.
    #[test]
    fn newer_build_counts_as_current() {
        let newer = testutil::ttf_of_build(BUILD_VERSION + 1);
        assert_eq!(build_version(&newer), Some(BUILD_VERSION + 1));
        assert!(is_current(&newer));
    }

    /// The three faces the app's text uses; Quill 8 (never drawn) is not built.
    #[test]
    fn the_three_text_faces_are_built() {
        let stems: Vec<&str> = Face::ALL.iter().map(|f| f.file_stem()).collect();
        assert_eq!(stems, ["RuneScape-Plain-11", "RuneScape-Plain-12", "RuneScape-Bold-12"]);
    }
}
