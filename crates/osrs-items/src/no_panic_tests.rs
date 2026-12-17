//! The wiki page reader and the saved list's reader never panic on bad bytes (FNS-1):
//! seeded mutations of a real-shaped wiki page and of a saved list (see osrs-mutate;
//! `OSRS_MUTATIONS=<n>` runs longer).

use osrs_mutate::assert_no_panic;

use crate::{cache_bytes, parse_cache, parse_page};

const PAGE: &str = include_str!("../tests/fixtures/wiki_page.json");

#[test]
fn no_panic_wiki_page() {
    assert_no_panic("parse_page", &[PAGE.as_bytes()], |b| drop(parse_page(&String::from_utf8_lossy(b))));
}

#[test]
fn no_panic_saved_list() {
    let (items, _) = parse_page(PAGE).unwrap();
    let saved = cache_bytes(&crate::ItemDb::from_items(items)).unwrap();
    assert_no_panic("parse_cache", &[&saved], |b| {
        if let Ok(db) = parse_cache(b) {
            let _ = (db.search("a", 20), db.id_for_name_folded(" LOBSTER "));
        }
    });
}
