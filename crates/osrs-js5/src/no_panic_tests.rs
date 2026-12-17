//! The JS5 decoders never panic on bad bytes (FNS-1): seeded mutations of synthetic
//! containers and reference tables, and of a cache list shaped as OpenRS2's (see
//! osrs-mutate; `OSRS_MUTATIONS=<n>` runs longer).

use osrs_mutate::assert_no_panic;

use crate::testutil::{container, reftable, reftable_with, TestGroup};
use crate::{check_crc, decode_container, find_group, latest_cache, RefTable};

#[test]
fn no_panic_containers() {
    let data: Vec<u8> = (0..300u32).map(|i| (i * 7 % 251) as u8).collect();
    let mut versioned = container(2, &data);
    versioned.extend([0, 5]);
    let seeds = [container(0, &data), container(1, &data), container(2, &data), versioned];
    let seeds: Vec<&[u8]> = seeds.iter().map(Vec::as_slice).collect();
    assert_no_panic("decode_container", &seeds, |b| {
        let _ = check_crc(b, 0, 1);
        let _ = decode_container(b);
    });
}

#[test]
fn no_panic_reference_tables() {
    let groups = || {
        vec![
            TestGroup { id: 6, name_hash: 11, files: vec![0, 1, 5] },
            TestGroup { id: 9, name_hash: -3, files: vec![0] },
            TestGroup { id: 40_000, name_hash: 7, files: (0..40).collect() },
        ]
    };
    let mut seeds = vec![reftable(5, &[1, 2, 3], &[]), reftable(6, &[0, 10], &[5, 6])];
    for flags in [0, 1, 4, 5] {
        seeds.push(reftable_with(7, flags, &groups()));
    }
    let seeds: Vec<&[u8]> = seeds.iter().map(Vec::as_slice).collect();
    assert_no_panic("RefTable::parse", &seeds, |b| {
        let _ = find_group(b, 7);
        if let Ok(t) = RefTable::parse(b) {
            let _ = (t.group(6), t.find(11));
        }
    });
}

#[test]
fn no_panic_cache_list() {
    let json = include_bytes!("../tests/fixtures/caches.json");
    assert_no_panic("latest_cache", &[json], |b| {
        let _ = latest_cache(&String::from_utf8_lossy(b));
    });
}
