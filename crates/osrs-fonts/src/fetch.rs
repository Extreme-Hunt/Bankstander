//! Downloads from the OpenRS2 archive: the cache list, two reference tables and two
//! small groups per font.

use osrs_js5::{RefTable, OpenRs2};

use crate::{build_face, djb2, format_err, latest_cache_id, Face, FontError};

const SPRITES: u32 = 8;
const METRICS: u32 = 13;

/// Downloads the newest live cache's font groups and builds every face ([`Face::ALL`]). Any failure
/// fails the whole call.
pub fn fetch_fonts() -> Result<Vec<(Face, Vec<u8>)>, FontError> {
    let rs2 = OpenRs2::new();
    let id = latest_cache_id(&rs2.caches_json()?)?;
    let sprite_index = RefTable::parse(&rs2.reference_table(id, SPRITES)?)?;
    let metric_index = RefTable::parse(&rs2.reference_table(id, METRICS)?)?;
    Face::ALL
        .into_iter()
        .map(|face| {
            let hash = djb2(face.name());
            let missing = |index| format_err(format!("cache {id}: no {} in index {index}", face.name()));
            let s = sprite_index.find(hash).and_then(|g| sprite_index.group(g)).ok_or_else(|| missing(SPRITES))?;
            let m = metric_index.find(hash).and_then(|g| metric_index.group(g)).ok_or_else(|| missing(METRICS))?;
            let ttf = build_face(face, &rs2.group(id, SPRITES, s)?, &rs2.group(id, METRICS, m)?)
                .map_err(|e| format_err(format!("cache {id}, {}: {e}", face.name())))?;
            Ok((face, ttf))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use skrifa::MetadataProvider;

    #[test]
    #[ignore = "downloads from archive.openrs2.org"]
    fn live_openrs2_builds_every_face() {
        let fonts = fetch_fonts().unwrap();
        assert_eq!(fonts.iter().map(|f| f.0).collect::<Vec<_>>(), Face::ALL);
        for (face, ttf) in &fonts {
            let f = skrifa::FontRef::new(ttf).unwrap();
            let unscaled = skrifa::instance::Size::unscaled();
            let m = f.metrics(unscaled, skrifa::instance::LocationRef::default());
            let a = f.charmap().map('A').unwrap();
            eprintln!(
                "{:?}: {} bytes, {} glyphs, ascender {}, descender {}, 'A' advance {:?}",
                face,
                ttf.len(),
                m.glyph_count,
                m.ascent,
                m.descent,
                f.glyph_metrics(unscaled, skrifa::instance::LocationRef::default()).advance_width(a)
            );
        }
    }
}
