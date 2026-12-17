//! The game-file parsers never panic on bad bytes (FNS-1): every truncation, every
//! flipped byte and seeded random edits of the real-shaped fixtures are refused or read,
//! never a panic. `OSRS_MUTATIONS=<n>` runs a longer sweep (see osrs-mutate).

use osrs_formats::{read_tags, Prefs, SwapFile};
use osrs_mutate::assert_no_panic;

const SWAPS: &[u8] = include_bytes!("fixtures/swaps_u0.dat");
const SWAPS_ALT: &[u8] = include_bytes!("fixtures/swapsalt_u0.dat");
const PREFS: [&[u8]; 3] =
    [include_bytes!("fixtures/prefs_u0.dat"), include_bytes!("fixtures/prefs_u10.dat"), include_bytes!("fixtures/prefs_pc.dat")];

/// What the app does with a swap file it reads: parse (strict and any version), then
/// write it back.
fn swaps(b: &[u8]) {
    let _ = SwapFile::version_of(b);
    let _ = SwapFile::parse(b);
    if let Ok(f) = SwapFile::parse_any_version(b) {
        let _ = f.unknown_version();
        let _ = f.to_bytes();
    }
}

#[test]
fn no_panic_entryswaps() {
    assert_no_panic("entryswaps", &[SWAPS], swaps);
}

#[test]
fn no_panic_entryswapsalt() {
    assert_no_panic("entryswapsalt", &[SWAPS_ALT], swaps);
}

/// What the app does with a preferences2 it reads: parse (strict and any version), read
/// a string straight from the bytes, the bank tags and hidden ground items, write back.
#[test]
fn no_panic_preferences2() {
    assert_no_panic("preferences2", &PREFS, |b| {
        let _ = Prefs::version_of(b);
        let _ = Prefs::read_str(b, 0x057a);
        let _ = Prefs::parse(b);
        if let Ok(p) = Prefs::parse_any_version(b) {
            let _ = read_tags(&p);
            let _ = p.hidden_ground_items();
            let _ = p.to_bytes();
            let _ = Prefs::merge(&p, &p, &p);
        }
    });
}
