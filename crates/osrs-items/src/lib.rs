//! OSRS item database sourced from the OSRS Wiki, plus item icons from RuneLite.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::time::Duration;

const USER_AGENT: &str = "bankstander";
const API_URL: &str = "https://oldschool.runescape.wiki/api.php";
const ICON_BASE: &str = "https://static.runelite.net/cache/item/icon/";
/// Rows requested per page; also the Bucket API's maximum `limit`.
const PAGE_SIZE: usize = 5000;
/// A complete wiki list is ~16k items; fewer than this means paging was truncated.
const MIN_PLAUSIBLE_ITEMS: usize = 10_000;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build()
}

fn check_plausible(count: usize) -> Result<(), String> {
    if count < MIN_PLAUSIBLE_ITEMS {
        Err(format!(
            "wiki returned only {count} items (expected at least {MIN_PLAUSIBLE_ITEMS}); list looks truncated"
        ))
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: i32,
    pub name: String,
    /// True for non-base forms (see `parse_page` for the rule).
    pub variant: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ItemDb {
    items: Vec<Item>,
    by_id: HashMap<i32, usize>,
    by_name: HashMap<String, i32>,
    /// Trimmed, lower-cased name to the id [`ItemDb::id_for_name`] would give one of its spellings.
    by_folded: HashMap<String, i32>,
}

impl ItemDb {
    pub fn from_items(items: Vec<Item>) -> ItemDb {
        let mut by_id = HashMap::new();
        let mut best: HashMap<String, (bool, i32)> = HashMap::new();
        for (idx, it) in items.iter().enumerate() {
            by_id.entry(it.id).or_insert(idx);
            // Base items beat variants; lowest id wins among equals.
            let key = (it.variant, it.id);
            best.entry(it.name.clone())
                .and_modify(|b| *b = (*b).min(key))
                .or_insert(key);
        }
        let mut folded: HashMap<String, (bool, i32)> = HashMap::new();
        for (n, &key) in &best {
            folded.entry(n.trim().to_lowercase()).and_modify(|b| *b = (*b).min(key)).or_insert(key);
        }
        let by_folded = folded.into_iter().map(|(n, (_, id))| (n, id)).collect();
        let by_name = best.into_iter().map(|(n, (_, id))| (n, id)).collect();
        ItemDb { items, by_id, by_name, by_folded }
    }

    pub fn get(&self, id: i32) -> Option<&Item> {
        self.by_id.get(&id).map(|&i| &self.items[i])
    }

    /// Case-insensitive search over base items (`variant == false`). Prefix matches
    /// come first, then substring matches, alphabetical within each group.
    /// Items are deduplicated by name, keeping the lowest id.
    pub fn search(&self, q: &str, limit: usize) -> Vec<&Item> {
        let q = q.to_lowercase();
        let mut lowest: HashMap<&str, &Item> = HashMap::new();
        for it in self.items.iter().filter(|i| !i.variant) {
            lowest
                .entry(it.name.as_str())
                .and_modify(|b| {
                    if it.id < b.id {
                        *b = it
                    }
                })
                .or_insert(it);
        }
        let mut hits: Vec<(bool, String, &Item)> = lowest
            .into_values()
            .filter_map(|it| {
                let lname = it.name.to_lowercase();
                lname.contains(&q).then(|| (!lname.starts_with(&q), lname, it))
            })
            .collect();
        hits.sort_by(|a, b| (a.0, &a.1, a.2.id).cmp(&(b.0, &b.1, b.2.id)));
        hits.into_iter().take(limit).map(|h| h.2).collect()
    }

    /// Id for an exact item name; base items win over variants, lowest id wins.
    pub fn id_for_name(&self, name: &str) -> Option<i32> {
        self.by_name.get(name).copied()
    }

    /// Like [`ItemDb::id_for_name`], but ignoring case and surrounding spaces (as the
    /// game matches names); base items still win over variants, then the lowest id.
    pub fn id_for_name_folded(&self, name: &str) -> Option<i32> {
        self.by_folded.get(&name.trim().to_lowercase()).copied()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Reads a saved list. Fields older saves kept (`icon_file`, `icons`) are ignored.
pub fn load_cache(path: &Path) -> io::Result<ItemDb> {
    let bytes = std::fs::read(path)?;
    let items: Vec<Item> = serde_json::from_slice(&bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(ItemDb::from_items(items))
}

pub fn save_cache(db: &ItemDb, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_vec(&db.items).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    // Write to a sibling temp file then rename, so a crash can't leave a torn cache.
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    bucket: Vec<Row>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Row {
    #[serde(default)]
    item_id: Vec<String>,
    item_name: Option<String>,
    page_name: Option<String>,
}

/// Parse one Bucket API response page into items; the bool says whether another
/// page may follow (the page was full).
///
/// Wiki rows are per page/version, with `item_id` a list. One `Item` is produced per
/// numeric id. Variant rule: the first id of a row is the base item and every further
/// id of the same row is a `variant` (additional versions sharing one name).
/// The `infobox_item` bucket does not expose noted/placeholder ids at all, so those
/// forms are absent from the data. Non-numeric ids (`N/A`, `histNNN`) are skipped, as
/// are rows without ids (non-item pages).
pub fn parse_page(json: &str) -> Result<(Vec<Item>, bool), String> {
    let page: Page = serde_json::from_str(json).map_err(|e| format!("bad wiki response: {e}"))?;
    if let Some(e) = page.error {
        return Err(format!("wiki error: {e}"));
    }
    let more = page.bucket.len() >= PAGE_SIZE;
    let mut items = Vec::new();
    for row in &page.bucket {
        let Some(name) = row.item_name.as_ref().or(row.page_name.as_ref()) else { continue };
        let ids = row.item_id.iter().filter_map(|s| s.trim().parse::<i32>().ok());
        for (n, id) in ids.enumerate() {
            items.push(Item { id, name: name.clone(), variant: n > 0 });
        }
    }
    Ok((items, more))
}

/// Fetch every item from the OSRS Wiki (untradeables included).
///
/// Endpoint: `GET https://oldschool.runescape.wiki/api.php?action=bucket&format=json&query=Q`
/// with `Q = bucket('infobox_item').select('page_name','item_id','item_name')
/// .orderBy('page_name','asc').limit(5000).offset(N).run()`, paged by `N` until a page
/// has fewer than 5000 rows. Sends User-Agent `bankstander` and sleeps briefly
/// between pages. Duplicate ids across pages keep their first occurrence. Returns
/// `Err` if the total is implausibly small (truncated paging).
pub fn fetch_all() -> Result<Vec<Item>, String> {
    let mut all: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut offset = 0usize;
    let agent = agent();
    loop {
        let query = format!(
            "bucket('infobox_item').select('page_name','item_id','item_name')\
             .orderBy('page_name','asc').limit({PAGE_SIZE}).offset({offset}).run()"
        );
        let body = agent
            .get(API_URL)
            .set("User-Agent", USER_AGENT)
            .query("action", "bucket")
            .query("format", "json")
            .query("query", &query)
            .call()
            .map_err(|e| format!("request failed: {e}"))?
            .into_string()
            .map_err(|e| format!("read failed: {e}"))?;
        let (items, more) = parse_page(&body)?;
        all.extend(items.into_iter().filter(|i| seen.insert(i.id)));
        if !more {
            check_plausible(all.len())?;
            return Ok(all);
        }
        offset += PAGE_SIZE;
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// RuneLite's picture of item `id`, drawn as the game draws it (36x32; stackables
/// show their big stack).
pub fn icon_url(id: i32) -> String {
    format!("{ICON_BASE}{id}.png")
}

/// Why an icon could not be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconError {
    /// RuneLite has no picture for the id (HTTP 404); asking again won't help.
    NotFound,
    /// Anything else (offline, a server error, a broken read); worth trying again later.
    Failed(String),
}

impl std::fmt::Display for IconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IconError::NotFound => write!(f, "RuneLite has no icon"),
            IconError::Failed(e) => write!(f, "{e}"),
        }
    }
}

/// Fetches item `id`'s PNG from RuneLite, with User-Agent `bankstander`.
pub fn fetch_icon(id: i32) -> Result<Vec<u8>, IconError> {
    icon_body(agent().get(&icon_url(id)).set("User-Agent", USER_AGENT).call())
}

/// The PNG of an icon response; a 404 is [`IconError::NotFound`].
fn icon_body(r: Result<ureq::Response, ureq::Error>) -> Result<Vec<u8>, IconError> {
    let resp = match r {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => return Err(IconError::NotFound),
        Err(e) => return Err(IconError::Failed(format!("icon request failed: {e}"))),
    };
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut buf)
        .map_err(|e| IconError::Failed(format!("icon read failed: {e}")))?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture_page() {
        let (items, _) = parse_page(include_str!("../tests/fixtures/wiki_page.json")).unwrap();
        assert!(items.iter().any(|i| i.id == 7409 && i.name == "Magic secateurs" && !i.variant));
        assert!(items.iter().any(|i| i.id == 22997 && !i.variant));
        // Pharaoh's sceptre lists ids 26948 and 26950: first is base, second is a variant.
        let p = |id| items.iter().find(|i| i.id == id).unwrap();
        assert!(!p(26948).variant);
        assert!(p(26950).variant);
        assert_eq!(p(26950).name, p(26948).name);
        assert!(items.iter().all(|i| i.id > 0));
    }

    #[test]
    fn parse_page_reports_more_when_full() {
        let (_, more) = parse_page(include_str!("../tests/fixtures/wiki_page.json")).unwrap();
        assert!(!more);
        let rows: Vec<String> = (0..PAGE_SIZE)
            .map(|i| format!(r#"{{"item_id":["{}"],"item_name":"A","image":["File:A.png"]}}"#, i + 1))
            .collect();
        let full = format!(r#"{{"bucket":[{}]}}"#, rows.join(","));
        assert!(parse_page(&full).unwrap().1);
        assert!(parse_page("not json").is_err());
    }

    fn it(id: i32, name: &str, variant: bool) -> Item {
        Item { id, name: name.into(), variant }
    }

    #[test]
    fn search_hides_variants_and_ranks_prefix_first() {
        let db = ItemDb::from_items(vec![
            it(1, "Ranarr seed", false),
            it(2, "Ranarr seed", true),
            it(3, "Grimy ranarr weed", false),
        ]);
        let r: Vec<i32> = db.search("ranarr", 10).iter().map(|i| i.id).collect();
        assert_eq!(r, vec![1, 3]);
    }

    #[test]
    fn search_dedups_by_name_keeping_lowest_id_and_limits() {
        let db = ItemDb::from_items(vec![
            it(9, "Puzzle box", false),
            it(4, "Puzzle box", false),
            it(5, "Puzzle piece", false),
        ]);
        let r: Vec<i32> = db.search("PUZZLE", 10).iter().map(|i| i.id).collect();
        assert_eq!(r, vec![4, 5]);
        assert_eq!(db.search("puzzle", 1).len(), 1);
        assert_eq!(db.id_for_name("Puzzle box"), Some(4));
        assert_eq!(db.id_for_name("nope"), None);
        assert_eq!(db.id_for_name_folded("  PUZZLE box "), Some(4));
        assert_eq!(db.id_for_name_folded("nope"), None);
    }

    #[test]
    fn old_items_cache_with_icons_field_loads() {
        // Saved by 12n (and before): the wiki picture fields are there and are ignored.
        let old = r#"[{"id":5295,"name":"Ranarr seed","icon_file":"Ranarr seed 1.png","icons":["Ranarr seed 1.png","Ranarr seed 5.png"],"variant":false},
                      {"id":995,"name":"Coins","icon_file":"Coins 1.png","variant":false}]"#;
        let dir = std::env::temp_dir().join(format!("osrs-items-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("items.json");
        std::fs::write(&path, old).unwrap();
        let db = load_cache(&path).unwrap();
        assert_eq!(db.len(), 2);
        assert_eq!(db.get(5295), Some(&it(5295, "Ranarr seed", false)));
        assert_eq!(db.id_for_name("Coins"), Some(995));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn icon_url_is_runelite_by_id() {
        assert_eq!(icon_url(995), "https://static.runelite.net/cache/item/icon/995.png");
        assert_eq!(icon_url(5295), "https://static.runelite.net/cache/item/icon/5295.png");
    }

    #[test]
    fn icon_404_is_not_found_other_errors_failed() {
        let status = |code| ureq::Error::Status(code, ureq::Response::new(code, "x", "").unwrap());
        assert_eq!(icon_body(Err(status(404))), Err(IconError::NotFound));
        assert!(matches!(icon_body(Err(status(500))), Err(IconError::Failed(_))));
        assert!(matches!(icon_body(Err(status(403))), Err(IconError::Failed(_))));
        assert_eq!(icon_body(Ok(ureq::Response::new(200, "OK", "png").unwrap())), Ok(b"png".to_vec()));
    }

    #[test]
    fn cache_roundtrip() {
        let (items, _) = parse_page(include_str!("../tests/fixtures/wiki_page.json")).unwrap();
        let db = ItemDb::from_items(items);
        let dir = std::env::temp_dir().join(format!("osrs-items-test-{}", std::process::id()));
        let path = dir.join("cache.json");
        save_cache(&db, &path).unwrap();
        assert!(!dir.join("cache.json.tmp").exists());
        let back = load_cache(&path).unwrap();
        assert_eq!(back.len(), db.len());
        assert_eq!(back.get(7409), db.get(7409));
        assert_eq!(back.get(7409).unwrap().name, "Magic secateurs");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plausibility_check() {
        assert!(check_plausible(MIN_PLAUSIBLE_ITEMS - 1).is_err());
        assert!(check_plausible(MIN_PLAUSIBLE_ITEMS).is_ok());
        assert!(check_plausible(0).is_err());
    }

    #[test]
    fn load_cache_missing_is_not_found() {
        let e = load_cache(std::path::Path::new("/definitely/not/here.json")).err().unwrap();
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
    }
}
