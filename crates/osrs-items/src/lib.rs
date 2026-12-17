//! OSRS item database sourced from the OSRS Wiki, plus item icons from RuneLite.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// `bankstander/<version> (OSRS settings editor)`: the app, its version and what it is
/// (it has no public URL), and no personal data.
pub const USER_AGENT: &str = concat!("bankstander/", env!("CARGO_PKG_VERSION"), " (OSRS settings editor)");
const API_URL: &str = "https://oldschool.runescape.wiki/api.php";
const ICON_BASE: &str = "https://static.runelite.net/cache/item/icon/";
/// Rows requested per page; also the Bucket API's maximum `limit`.
const PAGE_SIZE: usize = 5000;
/// How far each page's offset moves on: pages overlap by `PAGE_SIZE - PAGE_STEP` rows,
/// far more than the rows that share a sort key (at most 3 in December 2026), so rows
/// the wiki orders differently between requests are all on some page.
const PAGE_STEP: usize = 4900;
/// A wiki page is about 0.7 MB; a body bigger than this is refused.
const MAX_PAGE_BYTES: u64 = 8 << 20;
/// A complete wiki list is ~16k items; fewer than this means paging was truncated.
const MIN_PLAUSIBLE_ITEMS: usize = 10_000;
/// A complete list is 4 pages; more than this means the wiki keeps sending full pages
/// (a paging bug), and the download stops.
const MAX_PAGES: usize = 20;
/// The whole of one wiki page's request, from connecting to the last byte.
const PAGE_DEADLINE: Duration = Duration::from_secs(60);
/// The whole of one icon's request.
const ICON_DEADLINE: Duration = Duration::from_secs(30);
/// An icon is 1 to 2 KB; a body bigger than this is refused.
const MAX_ICON_BYTES: u64 = 1 << 20;

/// The process's one HTTP client: it keeps connections open, so icons after the first
/// reuse a connection instead of each paying a TLS handshake. Each request also gets a
/// deadline for the whole of it, so a server that trickles bytes can't hold it open.
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| build_agent(true))
}

/// The client's settings. Only tests pass `https_only = false`, to talk to a local server;
/// the app never follows or requests a plain-http URL.
fn build_agent(https_only: bool) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(https_only)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .user_agent(USER_AGENT)
        .build()
}

/// Why the item list could not be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemsError {
    /// The request or its read failed (offline, a timeout); worth trying again later.
    Network(String),
    /// The wiki answered, but not with the list it should (an HTTP error status, not its
    /// JSON, an error page, or full pages for ever).
    Format(String),
    /// The whole list held only this many items, so the paging was cut short.
    Truncated(usize),
}

impl std::fmt::Display for ItemsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ItemsError::Network(e) => write!(f, "offline ({e})"),
            ItemsError::Format(e) => write!(f, "{e}"),
            ItemsError::Truncated(n) => write!(
                f,
                "wiki returned only {n} items (expected at least {MIN_PLAUSIBLE_ITEMS}); list looks truncated"
            ),
        }
    }
}

impl std::error::Error for ItemsError {}

fn check_plausible(count: usize) -> Result<(), ItemsError> {
    if count < MIN_PLAUSIBLE_ITEMS {
        Err(ItemsError::Truncated(count))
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
    /// What [`ItemDb::search`] scans: each base item name once (its lowest id),
    /// lower-cased, with that item's index, sorted by (lower-cased name, id).
    search_names: Vec<(String, usize)>,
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
        let mut lowest: HashMap<&str, usize> = HashMap::new();
        for (idx, it) in items.iter().enumerate().filter(|(_, i)| !i.variant) {
            lowest.entry(it.name.as_str()).and_modify(|b| if it.id < items[*b].id { *b = idx }).or_insert(idx);
        }
        let mut search_names: Vec<(String, usize)> =
            lowest.into_values().map(|idx| (items[idx].name.to_lowercase(), idx)).collect();
        search_names.sort_by(|a, b| (&a.0, items[a.1].id).cmp(&(&b.0, items[b.1].id)));
        ItemDb { items, by_id, by_name, by_folded, search_names }
    }

    pub fn get(&self, id: i32) -> Option<&Item> {
        self.by_id.get(&id).map(|&i| &self.items[i])
    }

    /// Case-insensitive search over base items (`variant == false`). Prefix matches
    /// come first, then substring matches, alphabetical within each group.
    /// Items are deduplicated by name, keeping the lowest id.
    ///
    /// One scan of the names lower-cased and sorted at [`ItemDb::from_items`], with
    /// nothing allocated per item.
    pub fn search(&self, q: &str, limit: usize) -> Vec<&Item> {
        let q = q.to_lowercase();
        let mut prefix = Vec::new();
        let mut inside = Vec::new();
        for (lname, idx) in &self.search_names {
            if lname.starts_with(&q) {
                prefix.push(&self.items[*idx]);
                if prefix.len() >= limit {
                    break; // the substring matches come after these
                }
            } else if inside.len() < limit && lname.contains(&q) {
                inside.push(&self.items[*idx]);
            }
        }
        prefix.extend(inside);
        prefix.truncate(limit);
        prefix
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
    parse_cache(&std::fs::read(path)?)
}

/// A saved list's bytes, as [`load_cache`] reads them.
pub fn parse_cache(bytes: &[u8]) -> io::Result<ItemDb> {
    let items: Vec<Item> = serde_json::from_slice(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(ItemDb::from_items(items))
}

/// The list as [`load_cache`] reads it. The app writes it (whole, through its one atomic
/// write) where it keeps its caches.
pub fn cache_bytes(db: &ItemDb) -> io::Result<Vec<u8>> {
    serde_json::to_vec(&db.items).map_err(io::Error::other)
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
    /// `<page>#<version>`: the sort key, nearly unique (see [`PAGE_STEP`]).
    page_name_sub: Option<String>,
}

/// One page as [`fetch_pages`] needs it: its items, every row's sort key in order, and
/// whether another page may follow.
struct Parsed {
    items: Vec<Item>,
    keys: Vec<String>,
    more: bool,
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
pub fn parse_page(json: &str) -> Result<(Vec<Item>, bool), ItemsError> {
    parse_rows(json).map(|p| (p.items, p.more))
}

/// [`parse_page`], with the rows' sort keys.
fn parse_rows(json: &str) -> Result<Parsed, ItemsError> {
    let page: Page = serde_json::from_str(json).map_err(|e| ItemsError::Format(format!("bad wiki response: {e}")))?;
    if let Some(e) = page.error {
        return Err(ItemsError::Format(format!("wiki error: {e}")));
    }
    let more = page.bucket.len() >= PAGE_SIZE;
    let mut items = Vec::new();
    let mut keys = Vec::with_capacity(page.bucket.len());
    for row in page.bucket {
        keys.push(row.page_name_sub.or_else(|| row.page_name.clone()).unwrap_or_default());
        let Some(name) = row.item_name.or(row.page_name) else { continue };
        let ids = row.item_id.iter().filter_map(|s| s.trim().parse::<i32>().ok());
        for (n, id) in ids.enumerate() {
            items.push(Item { id, name: name.clone(), variant: n > 0 });
        }
    }
    Ok(Parsed { items, keys, more })
}

/// The Bucket query for the page at `offset`: sorted by `page_name_sub`, the only sort
/// key a query can have (a second `orderBy` is an error there).
fn page_query(offset: usize) -> String {
    format!(
        "bucket('infobox_item').select('page_name','page_name_sub','item_id','item_name')\
         .orderBy('page_name_sub','asc').limit({PAGE_SIZE}).offset({offset}).run()"
    )
}

/// Fetch every item from the OSRS Wiki (untradeables included).
///
/// Endpoint: `GET https://oldschool.runescape.wiki/api.php?action=bucket&format=json&query=Q`
/// with `Q` from [`page_query`], paged as [`fetch_pages`] says. Sends [`USER_AGENT`] and
/// sleeps briefly between pages. Returns `Err` if the total is implausibly small
/// (truncated paging).
pub fn fetch_all() -> Result<Vec<Item>, ItemsError> {
    let page = |offset: usize| {
        let resp = agent()
            .get(API_URL)
            .timeout(PAGE_DEADLINE)
            .query("action", "bucket")
            .query("format", "json")
            .query("query", &page_query(offset))
            .call()
            .map_err(request_error)?;
        page_body(resp)
    };
    fetch_pages(page, Duration::from_millis(500))
}

/// A wiki page's text, refused over [`MAX_PAGE_BYTES`] (see [`body_capped`]).
fn page_body(resp: ureq::Response) -> Result<String, ItemsError> {
    let bytes = body_capped(resp, MAX_PAGE_BYTES).map_err(|e| match e {
        BodyError::Read(e) => ItemsError::Network(format!("read failed: {e}")),
        BodyError::TooBig(e) => ItemsError::Format(e),
    })?;
    String::from_utf8(bytes).map_err(|_| ItemsError::Format("the wiki's answer is not UTF-8 text".into()))
}

/// Why [`body_capped`] gave no body.
enum BodyError {
    /// The read failed (a broken connection).
    Read(String),
    /// The body is over the cap.
    TooBig(String),
}

/// `cap` for people, exactly: "8 MiB", "64 KB", else in bytes (as osrs-js5 says it).
fn limit(cap: u64) -> String {
    match cap {
        c if c >= 1 << 20 && c % (1 << 20) == 0 => format!("{} MiB", c >> 20),
        c if c >= 1 << 10 && c % (1 << 10) == 0 => format!("{} KB", c >> 10),
        c => format!("{c} bytes"),
    }
}

/// The body of `resp`, if it is no more than `cap` bytes: refused at once when its
/// Content-Length says more, else read up to one byte past the cap.
fn body_capped(resp: ureq::Response, cap: u64) -> Result<Vec<u8>, BodyError> {
    if let Some(n) = resp.header("Content-Length").and_then(|v| v.trim().parse::<u64>().ok()) {
        if n > cap {
            return Err(BodyError::TooBig(format!("the download is {n} bytes, over the {} limit", limit(cap))));
        }
    }
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(resp.into_reader(), cap + 1), &mut buf)
        .map_err(|e| BodyError::Read(e.to_string()))?;
    if buf.len() as u64 > cap {
        return Err(BodyError::TooBig(format!("the download is larger than {}", limit(cap))));
    }
    Ok(buf)
}

/// A failed request of [`fetch_all`] as an [`ItemsError`]: an HTTP error status (a 503,
/// say) is the wiki answering, so a format error; any other failure is the network's.
fn request_error(e: ureq::Error) -> ItemsError {
    match e {
        ureq::Error::Status(code, resp) => ItemsError::Format(format!("the wiki answered HTTP {code} {}", resp.status_text())),
        e => ItemsError::Network(format!("request failed: {e}")),
    }
}

/// The paging of [`fetch_all`]: `page(offset)` gets one page's body, and `pause` is
/// waited between pages. Pages overlap (see [`PAGE_STEP`]) and an id is kept once, at
/// its first row. Each page must meet the one before (see [`pages_meet`]); when one
/// doesn't, the list moved under the download, and it is fetched again from the start,
/// once. Stops with an error after [`MAX_PAGES`] full pages.
fn fetch_pages(mut page: impl FnMut(usize) -> Result<String, ItemsError>, pause: Duration) -> Result<Vec<Item>, ItemsError> {
    for attempt in 0..2 {
        if attempt > 0 {
            std::thread::sleep(pause);
        }
        if let Some(all) = fetch_pass(&mut page, pause)? {
            check_plausible(all.len())?;
            return Ok(all);
        }
    }
    Err(ItemsError::Format("the wiki's item list changed while it was read, twice; try again later".into()))
}

/// One pass of [`fetch_pages`]: the list, or `None` when two pages didn't meet.
fn fetch_pass(page: &mut impl FnMut(usize) -> Result<String, ItemsError>, pause: Duration) -> Result<Option<Vec<Item>>, ItemsError> {
    let mut all: Vec<Item> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut last_keys: Vec<String> = Vec::new();
    for n in 0..MAX_PAGES {
        if n > 0 {
            std::thread::sleep(pause);
        }
        let p = parse_rows(&page(n * PAGE_STEP)?)?;
        // Pages are matched up by their rows' sort keys: a row without one (the API no
        // longer sends the column) can't be.
        if (n > 0 || p.more) && p.keys.iter().any(String::is_empty) {
            return Err(ItemsError::Format("the wiki's item list has rows with no sort key (page_name_sub or page_name), so it can't be read page by page".into()));
        }
        if n > 0 && !pages_meet(&last_keys, &p.keys) {
            return Ok(None);
        }
        all.extend(p.items.into_iter().filter(|i| seen.insert(i.id)));
        if !p.more {
            return Ok(Some(all));
        }
        last_keys = p.keys;
    }
    Err(ItemsError::Format(format!(
        "the wiki sent more than {MAX_PAGES} full pages, so the download stopped (a whole list is about 4)"
    )))
}

/// Whether page `next` (sort keys in order) picks up where `prev` left off with nothing
/// skipped: its first key is on `prev`, neither `prev`'s first nor its last. Then `next`
/// starts inside `prev` (on the overlap), every key between is wholly on one of them, and
/// all of `prev`'s last key's rows, however the wiki ordered them this time, are on
/// `next`. Keys are compared for equality only, so the wiki's collation doesn't matter.
fn pages_meet(prev: &[String], next: &[String]) -> bool {
    let (Some(first), Some(prev_first), Some(prev_last)) = (next.first(), prev.first(), prev.last()) else {
        return false;
    };
    first != prev_first && first != prev_last && prev.contains(first)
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

/// Fetches item `id`'s PNG from RuneLite, with [`USER_AGENT`].
pub fn fetch_icon(id: i32) -> Result<Vec<u8>, IconError> {
    fetch_icon_at(agent(), &icon_url(id), ICON_DEADLINE)
}

/// [`fetch_icon`] from `url` with `agent`, the whole request within `deadline`.
fn fetch_icon_at(agent: &ureq::Agent, url: &str, deadline: Duration) -> Result<Vec<u8>, IconError> {
    icon_body(agent.get(url).timeout(deadline).call())
}

/// The PNG of an icon response; a 404 is [`IconError::NotFound`].
fn icon_body(r: Result<ureq::Response, ureq::Error>) -> Result<Vec<u8>, IconError> {
    let resp = match r {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => return Err(IconError::NotFound),
        Err(e) => return Err(IconError::Failed(format!("icon request failed: {e}"))),
    };
    body_capped(resp, MAX_ICON_BYTES).map_err(|e| match e {
        BodyError::Read(e) => IconError::Failed(format!("icon read failed: {e}")),
        BodyError::TooBig(e) => IconError::Failed(format!("icon refused: {e}")),
    })
}

#[cfg(test)]
mod no_panic_tests;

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
    fn icon_body_over_the_cap_is_refused() {
        let big = "x".repeat(MAX_ICON_BYTES as usize + 1);
        let r = icon_body(Ok(ureq::Response::new(200, "OK", &big).unwrap()));
        assert!(matches!(&r, Err(IconError::Failed(e)) if e.contains("larger")), "{r:?}");
        let fits = "x".repeat(MAX_ICON_BYTES as usize);
        assert_eq!(icon_body(Ok(ureq::Response::new(200, "OK", &fits).unwrap())).unwrap().len(), fits.len());
    }

    /// Requests name the app, its version and the project, and nothing personal.
    #[test]
    fn requests_send_a_versioned_user_agent() {
        use std::io::{BufRead, Write};
        assert_eq!(USER_AGENT, format!("bankstander/{} (OSRS settings editor)", env!("CARGO_PKG_VERSION")));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = std::io::BufReader::new(s.try_clone().unwrap());
            let mut agent = None;
            let mut line = String::new();
            while r.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("user-agent:") {
                    agent = Some(line[line.len() - v.len()..].trim().to_owned());
                }
                line.clear();
            }
            let _ = (&s).write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            agent
        });
        let r = fetch_icon_at(&build_agent(false), &format!("http://127.0.0.1:{port}/1.png"), Duration::from_secs(10));
        assert_eq!(r, Err(IconError::NotFound));
        assert_eq!(server.join().unwrap().as_deref(), Some(USER_AGENT));
    }

    /// A server that sends the body a byte at a time, each well within the read
    /// timeout, can't hold an icon request open past its deadline.
    #[test]
    fn icon_request_has_a_total_deadline() {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
            // Gives up after 10 s, so a missing deadline fails the test rather than hangs it.
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(200));
                if s.write_all(b"x").is_err() {
                    return;
                }
            }
        });
        let t = std::time::Instant::now();
        let r = fetch_icon_at(&build_agent(false), &format!("http://127.0.0.1:{port}/1.png"), Duration::from_secs(1));
        assert!(matches!(r, Err(IconError::Failed(_))), "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(5), "took {:?}", t.elapsed());
    }

    /// The shared client refuses a plain-http URL before connecting to anything.
    #[test]
    fn the_client_is_https_only() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let r = fetch_icon_at(agent(), &format!("http://127.0.0.1:{port}/1.png"), Duration::from_secs(5));
        assert!(matches!(r, Err(IconError::Failed(_))), "{r:?}");
        assert!(listener.accept().is_err(), "the client connected over plain http");
    }

    #[test]
    fn requests_share_one_client() {
        assert!(std::ptr::eq(agent(), agent()));
    }

    fn page_of(ids: std::ops::Range<usize>) -> String {
        let rows: Vec<String> =
            ids.map(|i| format!(r#"{{"page_name_sub":"Item {i:06}","item_id":["{}"],"item_name":"Item {i}"}}"#, i + 1)).collect();
        format!(r#"{{"bucket":[{}]}}"#, rows.join(","))
    }

    #[test]
    fn paging_stops_on_a_short_page_and_after_too_many_full_ones() {
        let mut asked = Vec::new();
        let page = |offset: usize| {
            asked.push(offset);
            let n = if offset < 3 * PAGE_STEP { PAGE_SIZE } else { 200 };
            Ok(page_of(offset..offset + n))
        };
        let items = fetch_pages(page, Duration::ZERO).unwrap();
        assert_eq!(asked, [0, PAGE_STEP, 2 * PAGE_STEP, 3 * PAGE_STEP]);
        assert_eq!(items.len(), 3 * PAGE_STEP + 200);
        // A wiki whose pages never end.
        let mut pages = 0;
        let endless = |offset: usize| {
            pages += 1;
            Ok(page_of(offset..offset + PAGE_SIZE))
        };
        let e = fetch_pages(endless, Duration::ZERO).unwrap_err();
        assert_eq!(pages, MAX_PAGES);
        assert!(e.to_string().contains("more than 20 full pages"), "{e}");
        // A wiki that ignores the offset sends the same full page: its pages don't meet.
        let mut pages = 0;
        let same = |_| {
            pages += 1;
            Ok(page_of(0..PAGE_SIZE))
        };
        let e = fetch_pages(same, Duration::ZERO).unwrap_err();
        assert_eq!(pages, 4, "two tries of two pages");
        assert!(e.to_string().contains("changed while it was read"), "{e}");
    }

    /// One wiki row: its unique-ish sort key (`page_name_sub`) and one id.
    fn row(key: &str, id: usize) -> String {
        format!(r#"{{"page_name_sub":"{key}","page_name":"{key}","item_id":["{id}"],"item_name":"Item {id}"}}"#)
    }

    /// A fake wiki over `rows` (sorted by key, ties in a run of equal keys): request `n`
    /// serves `rows_for(n)` from `offset`, up to a page.
    /// The offsets a fake wiki was asked for.
    type Asked = std::rc::Rc<std::cell::RefCell<Vec<usize>>>;

    fn wiki(mut rows_for: impl FnMut(usize) -> Vec<(String, usize)>) -> (impl FnMut(usize) -> Result<String, ItemsError>, Asked) {
        let asked = Asked::default();
        let log = asked.clone();
        let mut n = 0;
        let page = move |offset: usize| {
            log.borrow_mut().push(offset);
            let rows = rows_for(n);
            n += 1;
            let body: Vec<String> = rows.iter().skip(offset).take(PAGE_SIZE).map(|(k, id)| row(k, *id)).collect();
            Ok(format!(r#"{{"bucket":[{}]}}"#, body.join(",")))
        };
        (page, asked)
    }

    /// 12 000 rows with a tie of two around each page boundary: `(key, id)`, ids 1..
    fn tied_rows(swap: bool) -> Vec<(String, usize)> {
        let mut rows: Vec<(String, usize)> = (0..12_000).map(|i| (format!("Item {i:05}"), i + 1)).collect();
        // Rows 4999 and 5000 (and 9999, 10000) share a key; the wiki may order them either
        // way on each request.
        for at in [4999, 9999] {
            rows[at + 1].0 = rows[at].0.clone();
            if swap {
                rows.swap(at, at + 1);
            }
        }
        rows
    }

    /// Ties ordered differently on each request don't lose a row at a page boundary: pages
    /// overlap, and an id is kept once.
    #[test]
    fn paging_keeps_rows_whose_ties_reorder_between_requests() {
        let (page, asked) = wiki(|n| tied_rows(n % 2 == 1));
        let items = fetch_pages(page, Duration::ZERO).unwrap();
        let mut ids: Vec<i32> = items.iter().map(|i| i.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, (1..=12_000).collect::<Vec<i32>>(), "every row once");
        assert_eq!(*asked.borrow(), [0, PAGE_STEP, 2 * PAGE_STEP], "pages overlap by {}", PAGE_SIZE - PAGE_STEP);
    }

    /// When the list moved under the download by more than the overlap (rows removed
    /// before a boundary, so the next page starts past rows never read), the pages don't
    /// meet: the list is fetched again, once.
    #[test]
    fn paging_fetches_again_when_the_list_moves_by_more_than_the_overlap() {
        // 300 rows near the start go away after the first request.
        let shrunk = |n: usize| {
            let mut rows = tied_rows(false);
            if n >= 1 {
                rows.drain(1..301);
            }
            rows
        };
        let (page, asked) = wiki(shrunk);
        let items = fetch_pages(page, Duration::ZERO).unwrap();
        assert_eq!(items.len(), 11_700, "the second, steady pass");
        assert_eq!(*asked.borrow(), [0, PAGE_STEP, 0, PAGE_STEP, 2 * PAGE_STEP], "stopped at the gap, then again from the start");
        // Rows added instead only make the overlap bigger: nothing to fetch again.
        let grown = |n: usize| {
            let mut rows = tied_rows(false);
            let added: Vec<(String, usize)> = (0..300 * n).map(|i| (format!("Item 00000 {i:05}"), 20_000 + i)).collect();
            rows.splice(1..1, added);
            rows
        };
        let (page, asked) = wiki(grown);
        assert!(fetch_pages(page, Duration::ZERO).unwrap().len() >= 12_000);
        assert_eq!(*asked.borrow(), [0, PAGE_STEP, 2 * PAGE_STEP]);

        // A list that keeps losing rows: an error after the second try.
        let moving = |n: usize| {
            let mut rows = tied_rows(false);
            rows.drain(1..1 + 300 * n);
            rows
        };
        let (page, _) = wiki(moving);
        let e = fetch_pages(page, Duration::ZERO).unwrap_err();
        assert!(matches!(&e, ItemsError::Format(m) if m.contains("changed while it was read")), "{e:?}");
    }

    /// Task 5 Minor 3: rows without a sort key (no `page_name_sub` nor `page_name`, say
    /// the API stopped returning the column) can't be paged: a distinct error, not "the
    /// list changed while it was read". A single short page needs no key.
    #[test]
    fn paging_without_sort_keys_says_so() {
        let keyless = |i: usize| format!(r#"{{"item_id":["{}"],"item_name":"Item {i}"}}"#, i + 1);
        let full = |_| Ok(format!(r#"{{"bucket":[{}]}}"#, (0..PAGE_SIZE).map(keyless).collect::<Vec<_>>().join(",")));
        let e = fetch_pages(full, Duration::ZERO).unwrap_err();
        assert!(matches!(&e, ItemsError::Format(m) if m.contains("no sort key")), "{e:?}");
        let short = |_| Ok(format!(r#"{{"bucket":[{}]}}"#, (0..3).map(keyless).collect::<Vec<_>>().join(",")));
        assert!(fetch_pages(short, Duration::ZERO).is_err_and(|e| !e.to_string().contains("no sort key")), "only a plausibility error");
    }

    /// The query pages by `page_name_sub` (one row per item version), the Bucket API's
    /// only sort key per query (a second orderBy is an error there).
    #[test]
    fn the_query_sorts_by_the_row_key() {
        assert_eq!(
            page_query(4900),
            "bucket('infobox_item').select('page_name','page_name_sub','item_id','item_name')\
             .orderBy('page_name_sub','asc').limit(5000).offset(4900).run()"
        );
    }

    /// A wiki page over its cap is refused: at once when Content-Length says so, else
    /// once one byte past it is read.
    #[test]
    fn a_page_over_the_cap_is_refused() {
        let declared: ureq::Response = "HTTP/1.1 200 OK\r\nContent-Length: 9437184\r\n\r\n".parse().unwrap();
        let e = page_body(declared).unwrap_err();
        assert!(matches!(&e, ItemsError::Format(m) if m.contains("9437184 bytes") && m.contains("8 MiB")), "{e:?}");
        let big = "x".repeat(MAX_PAGE_BYTES as usize + 1);
        let e = page_body(ureq::Response::new(200, "OK", &big).unwrap()).unwrap_err();
        assert!(matches!(&e, ItemsError::Format(m) if m.contains("larger than 8 MiB")), "{e:?}");
        assert_eq!(page_body(ureq::Response::new(200, "OK", "{}").unwrap()).unwrap(), "{}");
    }

    /// A failed request stays a network error (Settings shows it as offline); a body that
    /// isn't the wiki's JSON is a format error.
    #[test]
    fn fetch_pages_tells_network_from_format() {
        let down = |_| Err(ItemsError::Network("request failed: no route".into()));
        let e = fetch_pages(down, Duration::ZERO).unwrap_err();
        assert!(matches!(&e, ItemsError::Network(m) if m.contains("no route")), "{e:?}");
        assert!(e.to_string().starts_with("offline"), "{e}");
        let garbled = |_| Ok("not json".to_string());
        let e = fetch_pages(garbled, Duration::ZERO).unwrap_err();
        assert!(matches!(e, ItemsError::Format(_)), "{e:?}");
        let short = |_| Ok(page_of(0..10));
        assert_eq!(fetch_pages(short, Duration::ZERO).unwrap_err(), ItemsError::Truncated(10));
    }

    /// An HTTP error status is the wiki answering, not being offline: a format error
    /// that names the status.
    #[test]
    fn an_http_error_status_is_not_offline() {
        let resp = ureq::Response::new(503, "Service Unavailable", "").unwrap();
        let e = request_error(ureq::Error::Status(503, resp));
        assert!(matches!(&e, ItemsError::Format(_)), "{e:?}");
        assert!(!e.to_string().contains("offline") && e.to_string().contains("503"), "{e}");
    }

    /// The precomputed search finds what a plain sort of every match finds.
    #[test]
    fn search_matches_a_plain_sort_of_all_matches() {
        let words = ["Ranarr", "seed", "grimy", "Weed", "rune", "AXE", "of", "doom"];
        let items: Vec<Item> = (0..3000)
            .map(|i: i32| {
                let w = |k: i32| words[((i / k) as usize) % words.len()];
                it(3000 - i, &format!("{} {}{}", w(1), w(3), if i % 4 == 0 { " " } else { "" }), i % 7 == 0)
            })
            .collect();
        let db = ItemDb::from_items(items.clone());
        let plain = |q: &str, limit: usize| -> Vec<i32> {
            let q = q.to_lowercase();
            let mut lowest: HashMap<&str, &Item> = HashMap::new();
            for it in items.iter().filter(|i| !i.variant) {
                lowest.entry(&it.name).and_modify(|b| if it.id < b.id { *b = it }).or_insert(it);
            }
            let mut hits: Vec<(bool, String, i32)> = lowest
                .into_values()
                .filter_map(|it| {
                    let l = it.name.to_lowercase();
                    l.contains(&q).then(|| (!l.starts_with(&q), l, it.id))
                })
                .collect();
            hits.sort();
            hits.into_iter().take(limit).map(|h| h.2).collect()
        };
        for q in ["a", "R", "seed", "weed ", "d d", "rune axe", "zz", ""] {
            for limit in [1, 5, 50, 1000] {
                let got: Vec<i32> = db.search(q, limit).iter().map(|i| i.id).collect();
                assert_eq!(got, plain(q, limit), "{q:?} {limit}");
            }
        }
    }

    #[test]
    fn search_orders_by_lower_cased_name_then_id() {
        let db = ItemDb::from_items(vec![
            it(7, "rune axe", false),
            it(3, "Rune axe", false),
            it(5, "Axe of doom", false),
            it(9, "Rune arrow", false),
            it(2, "Axe", true),
        ]);
        let r: Vec<i32> = db.search("axe", 10).iter().map(|i| i.id).collect();
        // Prefix matches first, then the rest; names differing only in case both stay.
        assert_eq!(r, vec![5, 3, 7]);
        let r: Vec<i32> = db.search("RUNE A", 10).iter().map(|i| i.id).collect();
        assert_eq!(r, vec![9, 3, 7]);
        assert_eq!(db.search("rune", 2).len(), 2);
        assert_eq!(db.search("axe", 1).iter().map(|i| i.id).collect::<Vec<_>>(), vec![5]);
        assert!(db.search("zzz", 10).is_empty());
    }

    #[test]
    fn cache_roundtrip() {
        let (items, _) = parse_page(include_str!("../tests/fixtures/wiki_page.json")).unwrap();
        let db = ItemDb::from_items(items);
        let dir = std::env::temp_dir().join(format!("osrs-items-test-{}", std::process::id()));
        let path = dir.join("cache.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, cache_bytes(&db).unwrap()).unwrap();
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

    /// Time of one search over the real item list when this machine has one, else 16k
    /// made-up items (run with `cargo test --release -p osrs-items bench_ -- --ignored --nocapture`).
    /// The live list, paged as the app pages it: whole, each id once.
    #[test]
    #[ignore = "downloads from the OSRS Wiki"]
    fn live_list_is_whole() {
        let items = fetch_all().unwrap();
        let ids: std::collections::HashSet<i32> = items.iter().map(|i| i.id).collect();
        eprintln!("{} items", items.len());
        assert_eq!(ids.len(), items.len());
        assert!(items.len() > 15_000, "{}", items.len());
    }

    #[test]
    #[ignore = "needs a release build to mean anything; run with --ignored --nocapture"]
    fn bench_search() {
        let real = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("bankstander/cache/items.json"));
        let db = real.and_then(|p| load_cache(&p).ok()).unwrap_or_else(|| {
            ItemDb::from_items((0..16_000).map(|i| it(i, &format!("Item number {i}"), i % 5 == 0)).collect())
        });
        for q in ["a", "ran", "ranarr seed"] {
            let n = 50;
            let t = std::time::Instant::now();
            for _ in 0..n {
                std::hint::black_box(db.search(q, 50));
            }
            eprintln!("search {q:?} over {} items: {:.3} ms", db.len(), t.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
    }
}
