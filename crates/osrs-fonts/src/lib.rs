//! The four RuneScape interface fonts, built at run time from OpenRS2 cache groups.
//!
//! Each font is an index-8 sprite group of 256 glyph frames (one per CP-1252 byte) plus
//! an index-13 group holding 256 advances and the ascent. Both are found by the font's
//! name hash in the reference tables, downloaded per group, and turned into a small TTF.
//! No Jagex data is bundled: the TTFs exist only in the app's data folder.
//! Format reference: `docs/superpowers/specs/references/osrs-font-research.md` §4.

mod fetch;
mod sprite;
mod ttf;

use std::fmt;
use std::io;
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
    Quill8,
}

impl Face {
    pub const ALL: [Face; 4] = [Face::Plain11, Face::Plain12, Face::Bold12, Face::Quill8];

    /// The cache name its groups are found by (djb2-hashed).
    pub fn name(self) -> &'static str {
        match self {
            Face::Plain11 => "p11_full",
            Face::Plain12 => "p12_full",
            Face::Bold12 => "b12_full",
            Face::Quill8 => "q8_full",
        }
    }

    /// File stem and PostScript name.
    pub fn file_stem(self) -> &'static str {
        match self {
            Face::Plain11 => "RuneScape-Plain-11",
            Face::Plain12 => "RuneScape-Plain-12",
            Face::Bold12 => "RuneScape-Bold-12",
            Face::Quill8 => "RuneScape-Quill-8",
        }
    }

    /// Family name written into the font.
    pub fn family(self) -> &'static str {
        match self {
            Face::Plain11 => "RuneScape Plain 11",
            Face::Plain12 => "RuneScape Plain 12",
            Face::Bold12 => "RuneScape Bold 12",
            Face::Quill8 => "RuneScape Quill 8",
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

fn font_path(dir: &Path, face: Face) -> std::path::PathBuf {
    dir.join(format!("{}.ttf", face.file_stem()))
}

/// A failed `save_fonts`, and whether any saved font had already been replaced.
#[derive(Debug)]
pub struct SaveError {
    pub error: io::Error,
    /// False: every font file on disk is as it was before the call.
    pub replaced_some: bool,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for SaveError {}

/// Writes one `<file_stem>.ttf` per face. Every face is written to a temp file first;
/// only when all of them are written are they renamed into place. Temp files are
/// removed on any error.
pub fn save_fonts(dir: &Path, fonts: &[(Face, Vec<u8>)]) -> Result<(), SaveError> {
    let kept = |error| SaveError { error, replaced_some: false };
    std::fs::create_dir_all(dir).map_err(kept)?;
    let tmps: Vec<_> = fonts.iter().map(|(face, _)| dir.join(format!("{}.ttf.tmp", face.file_stem()))).collect();
    let remove_tmps = || {
        for t in &tmps {
            let _ = std::fs::remove_file(t);
        }
    };
    for ((_, bytes), tmp) in fonts.iter().zip(&tmps) {
        if let Err(e) = std::fs::write(tmp, bytes) {
            remove_tmps();
            return Err(kept(e));
        }
    }
    for (i, ((face, _), tmp)) in fonts.iter().zip(&tmps).enumerate() {
        if let Err(error) = std::fs::rename(tmp, font_path(dir, *face)) {
            remove_tmps();
            return Err(SaveError { error, replaced_some: i > 0 });
        }
    }
    Ok(())
}

/// Whether egui's font parser (skrifa) and `ttf-parser` both accept `bytes`.
pub fn font_parses(bytes: &[u8]) -> bool {
    ttf::looks_valid(bytes) && skrifa::FontRef::from_index(bytes, 0).is_ok() && ttf_parser::Face::parse(bytes, 0).is_ok()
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

#[cfg(test)]
pub(crate) mod testutil;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_load_skips_missing_and_broken() {
        let dir = std::env::temp_dir().join(format!("osrs-fonts-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ttf = testutil::sample_ttf();
        save_fonts(&dir, &[(Face::Plain12, ttf.clone()), (Face::Bold12, b"not a font".to_vec())]).unwrap();
        let loaded = load_fonts(&dir);
        assert_eq!(loaded, vec![(Face::Plain12, ttf)]);
        assert!(!dir.join("RuneScape-Plain-12.ttf.tmp").exists(), "no temp file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_skips_truncated_font() {
        let dir = std::env::temp_dir().join(format!("osrs-fonts-trunc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ttf = testutil::sample_ttf();
        let cut = ttf[..ttf.len() / 2].to_vec();
        assert!(!font_parses(&cut));
        save_fonts(&dir, &[(Face::Plain11, ttf.clone()), (Face::Quill8, cut)]).unwrap();
        assert_eq!(load_fonts(&dir), vec![(Face::Plain11, ttf)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tmp_files(dir: &Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "tmp"))
            .collect()
    }

    #[test]
    fn save_writes_all_or_nothing() {
        let dir = std::env::temp_dir().join(format!("osrs-fonts-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let old: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, format!("old {f:?}").into_bytes())).collect();
        save_fonts(&dir, &old).unwrap();
        // The last face's temp path is a directory, so its write fails after three succeeded.
        std::fs::create_dir(dir.join("RuneScape-Quill-8.ttf.tmp")).unwrap();
        let new: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, b"new".to_vec())).collect();
        let e = save_fonts(&dir, &new).unwrap_err();
        assert!(!e.replaced_some);
        for (face, bytes) in &old {
            assert_eq!(&std::fs::read(font_path(&dir, *face)).unwrap(), bytes, "{face:?} untouched");
        }
        assert_eq!(tmp_files(&dir), Vec::<std::path::PathBuf>::new(), "no temp file left");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
