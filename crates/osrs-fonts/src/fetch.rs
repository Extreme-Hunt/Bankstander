//! Downloads from the OpenRS2 archive: the cache list, two reference tables and two
//! small groups per font.

use osrs_js5::{RefTable, OpenRs2};

use crate::{build_face, djb2, format_err, latest_cache_id, Face, FontError};

const SPRITES: u32 = 8;
const METRICS: u32 = 13;

/// Downloads the newest live cache's font groups and builds all four faces. Any failure
/// fails the whole call.
pub fn fetch_fonts() -> Result<Vec<(Face, Vec<u8>)>, FontError> {
    let rs2 = OpenRs2::new();
    let id = latest_cache_id(&rs2.caches_json()?)?;
    let sprite_index = RefTable::parse(&rs2.group(id, 255, SPRITES)?)?;
    let metric_index = RefTable::parse(&rs2.group(id, 255, METRICS)?)?;
    Face::ALL
        .into_iter()
        .map(|face| {
            let hash = djb2(face.name());
            let missing = |index| format_err(format!("cache {id}: no {} in index {index}", face.name()));
            let s = sprite_index.find(hash).ok_or_else(|| missing(SPRITES))?;
            let m = metric_index.find(hash).ok_or_else(|| missing(METRICS))?;
            let ttf = build_face(face, &rs2.group(id, SPRITES, s)?, &rs2.group(id, METRICS, m)?)
                .map_err(|e| format_err(format!("cache {id}, {}: {e}", face.name())))?;
            Ok((face, ttf))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads from archive.openrs2.org"]
    fn live_openrs2_builds_four_fonts() {
        let fonts = fetch_fonts().unwrap();
        assert_eq!(fonts.iter().map(|f| f.0).collect::<Vec<_>>(), Face::ALL);
        for (face, ttf) in &fonts {
            let f = ttf_parser::Face::parse(ttf, 0).unwrap();
            let a = f.glyph_index('A').unwrap();
            eprintln!(
                "{:?}: {} bytes, {} glyphs, ascender {}, descender {}, 'A' advance {:?}",
                face,
                ttf.len(),
                f.number_of_glyphs(),
                f.ascender(),
                f.descender(),
                f.glyph_hor_advance(a)
            );
        }
    }
}
