//! The definition decoders, the group splitter, the index build and the saved index's
//! reader never panic on bad bytes (FNS-1): seeded mutations of synthetic definitions
//! using every opcode the decoders know (see osrs-mutate; `OSRS_MUTATIONS=<n>` runs
//! longer).

use osrs_js5::testutil::{group, reftable_with, TestGroup};
use osrs_mutate::assert_no_panic;

use crate::testutil::{every_item_opcode, every_npc_opcode, every_object_opcode, Def};
use crate::{decode_item, decode_npc, decode_object, index_bytes, parse_index, split_group, MenuIndex, CacheInfo, ITEMS, NPCS, OBJECTS};

const CACHE: CacheInfo = CacheInfo { id: 2778, build: Some(243) };

#[test]
fn no_panic_definitions() {
    let item = every_item_opcode();
    let npc = every_npc_opcode();
    let object = every_object_opcode();
    assert_no_panic("decode_item", &[&item], |b| drop(decode_item(1, b)));
    assert_no_panic("decode_npc", &[&npc], |b| drop(decode_npc(1, b)));
    assert_no_panic("decode_object", &[&object], |b| drop(decode_object(1, b)));
}

/// The three groups' files and a reference table naming them.
fn groups() -> (Vec<u8>, [Vec<u8>; 3]) {
    let lobster = Def::new().name("Lobster").op(35).s("Eat").done();
    let table = reftable_with(
        7,
        0,
        &[
            TestGroup { id: OBJECTS, name_hash: 0, files: vec![0, 3] },
            TestGroup { id: NPCS, name_hash: 0, files: vec![0, 1] },
            TestGroup { id: ITEMS, name_hash: 0, files: vec![0, 1, 2] },
        ],
    );
    let objects = group(&[&every_object_opcode(), &Def::new().done()], 2);
    let npcs = group(&[&every_npc_opcode(), &Def::new().name("Banker").op(32).s("Bank").done()], 1);
    let items = group(&[&every_item_opcode(), &lobster, &lobster], 2);
    (table, [items, npcs, objects])
}

#[test]
fn no_panic_groups_and_index_build() {
    let (table, [items, npcs, objects]) = groups();
    MenuIndex::build(CACHE, &table, &items, &npcs, &objects).expect("the seeds build");
    assert_no_panic("split_group", &[&items, &objects], |b| {
        for files in [1, 2, 3, 40] {
            let _ = split_group(b, files);
        }
    });
    assert_no_panic("MenuIndex::build (items)", &[&items], |b| drop(MenuIndex::build(CACHE, &table, b, &npcs, &objects)));
    assert_no_panic("MenuIndex::build (table)", &[&table], |b| drop(MenuIndex::build(CACHE, b, &items, &npcs, &objects)));
}

#[test]
fn no_panic_saved_index() {
    let (table, [items, npcs, objects]) = groups();
    let saved = index_bytes(&MenuIndex::build(CACHE, &table, &items, &npcs, &objects).unwrap()).unwrap();
    assert!(parse_index(&saved).is_some(), "the seed reads");
    assert_no_panic("parse_index", &[&saved], |b| drop(parse_index(b)));
}
