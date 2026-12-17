//! Downloads from the OpenRS2 archive (archive.openrs2.org): the cache list and single
//! groups of a cache, decoded from their JS5 containers.

use std::io::Read;
use std::time::Duration;

use crate::{decode_container, format_err, GroupInfo, Js5Error, MAX_GROUP};

/// `bankstander/<version> (OSRS settings editor)`: the app, its version and what it is
/// (it has no public URL), and no personal data.
pub const USER_AGENT: &str = concat!("bankstander/", env!("CARGO_PKG_VERSION"), " (OSRS settings editor)");
const ARCHIVE: &str = "https://archive.openrs2.org";
/// The whole of one request, from connecting to the last byte: generous for a few MB
/// on a slow line, but a server that trickles bytes can't hold it open for ever.
const DEADLINE: Duration = Duration::from_secs(300);

/// An HTTP client for the archive, with the same agent settings as `osrs-items`.
pub struct OpenRs2 {
    agent: ureq::Agent,
}

impl Default for OpenRs2 {
    fn default() -> Self {
        Self::new()
    }
}

/// The client's settings. Only tests pass `https_only = false`, to talk to a local
/// server; the app never requests a plain-http URL.
fn agent(https_only: bool) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(https_only)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .timeout(DEADLINE)
        .user_agent(USER_AGENT)
        .build()
}

/// What a download is, for its cap: a body over it is refused, not cut short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    /// `caches.json`: about 1.4 MB (Dec 2026, some 2 700 caches), so room for years.
    CachesJson,
    /// One JS5 container: the largest group [`decode_container`] takes, its 9-byte
    /// header and 2-byte version trailer.
    Container,
}

impl Body {
    fn cap(self) -> u64 {
        match self {
            Body::CachesJson => 8 << 20,
            Body::Container => MAX_GROUP as u64 + 9 + 2,
        }
    }
}

/// What the server said identifies a `caches.json` it sent (its `ETag` and
/// `Last-Modified`), to ask next time whether it changed since. OpenRS2 sent neither in
/// December 2026; then every check gets the whole list, as before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Validators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Validators {
    pub fn is_empty(&self) -> bool {
        self.etag.is_none() && self.last_modified.is_none()
    }
}

/// The answer to [`OpenRs2::caches_json_since`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CachesJson {
    /// The list is the one the validators came with (HTTP 304).
    NotModified,
    /// The list, with what identifies it.
    Changed { json: String, validators: Validators },
}

/// A response header worth keeping as a validator: one that can go back into a header
/// line as it is (visible ASCII and spaces, not empty, not huge).
fn header_value(v: Option<&str>) -> Option<String> {
    let v = v?.trim();
    let fits = !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| b == b' ' || b.is_ascii_graphic());
    fits.then(|| v.to_string())
}

impl OpenRs2 {
    pub fn new() -> OpenRs2 {
        OpenRs2 { agent: agent(true) }
    }

    /// GETs `url` (conditionally, with `since`'s validators): the response, once its
    /// status is a success or a 304.
    fn call(&self, url: &str, since: &Validators) -> Result<ureq::Response, Js5Error> {
        let mut req = self.agent.get(url);
        if let Some(etag) = &since.etag {
            req = req.set("If-None-Match", etag);
        }
        if let Some(date) = &since.last_modified {
            req = req.set("If-Modified-Since", date);
        }
        req.call().map_err(|e| Js5Error::Http(format!("{url}: {e}")))
    }

    fn get(&self, url: &str, body: Body, since: &Validators) -> Result<Vec<u8>, Js5Error> {
        let resp = self.call(url, since)?;
        if resp.status() == 304 {
            return Err(Js5Error::Http(format!("{url}: HTTP 304 to a request that asked for the whole body")));
        }
        body_capped(resp, body.cap()).map_err(|e| e.error(url))
    }

    /// The archive's list of caches.
    pub fn caches_json(&self) -> Result<String, Js5Error> {
        let url = format!("{ARCHIVE}/caches.json");
        list_text(&url, self.get(&url, Body::CachesJson, &Validators::default())?)
    }

    /// The archive's list of caches, unless it is still the one `since` came with (a
    /// conditional GET; a server that ignores it sends the list, which is read as usual).
    pub fn caches_json_since(&self, since: &Validators) -> Result<CachesJson, Js5Error> {
        self.caches_json_at(&format!("{ARCHIVE}/caches.json"), since)
    }

    fn caches_json_at(&self, url: &str, since: &Validators) -> Result<CachesJson, Js5Error> {
        let resp = self.call(url, since)?;
        if resp.status() == 304 {
            if since.is_empty() {
                return Err(Js5Error::Http(format!("{url}: HTTP 304 to a request that asked for the whole list")));
            }
            return Ok(CachesJson::NotModified);
        }
        let validators =
            Validators { etag: header_value(resp.header("ETag")), last_modified: header_value(resp.header("Last-Modified")) };
        let bytes = body_capped(resp, Body::CachesJson.cap()).map_err(|e| e.error(url))?;
        Ok(CachesJson::Changed { json: list_text(url, bytes)?, validators })
    }

    fn container(&self, cache_id: u32, archive: u32, group: u32) -> Result<Vec<u8>, Js5Error> {
        let url = format!("{ARCHIVE}/caches/runescape/{cache_id}/archives/{archive}/groups/{group}.dat");
        self.get(&url, Body::Container, &Validators::default())
    }

    /// The reference table of index `archive` of cache `cache_id`, decompressed. It has
    /// no CRC to check against: it is trusted on TLS.
    pub fn reference_table(&self, cache_id: u32, archive: u32) -> Result<Vec<u8>, Js5Error> {
        decode_container(&self.container(cache_id, 255, archive)?)
    }

    /// Group `g` (from index `archive`'s reference table) of cache `cache_id`,
    /// decompressed, once its bytes match the table's CRC.
    pub fn group(&self, cache_id: u32, archive: u32, g: &GroupInfo) -> Result<Vec<u8>, Js5Error> {
        let bytes = self.container(cache_id, archive, g.id)?;
        check_crc(&bytes, g.crc, g.id)?;
        decode_container(&bytes)
    }
}

/// Checks container `bytes` of group `group` against `crc`, its reference table's
/// CRC-32. The CRC covers the container without its optional 2-byte version trailer.
pub fn check_crc(bytes: &[u8], crc: u32, group: u32) -> Result<(), Js5Error> {
    let kind = *bytes.first().ok_or_else(|| format_err("container is empty"))?;
    let clen = bytes.get(1..5).map(|s| u32::from_be_bytes(s.try_into().unwrap()) as usize).ok_or_else(|| format_err("container is truncated"))?;
    let header = if kind == 0 { 5 } else { 9 };
    let end = header + clen;
    // A container with no version trailer, or one cut short (decoding says so), is
    // checked whole.
    let covered = if bytes.len() == end + 2 { &bytes[..end] } else { bytes };
    if crc32fast::hash(covered) == crc {
        Ok(())
    } else {
        Err(Js5Error::Crc { group })
    }
}

/// The cache list's text (JSON): bytes from `url` that aren't UTF-8 are refused, as the
/// wiki's page is.
fn list_text(url: &str, bytes: Vec<u8>) -> Result<String, Js5Error> {
    String::from_utf8(bytes).map_err(|_| Js5Error::Format(format!("{url}: the cache list is not UTF-8 text")))
}

/// `cap` for people, exactly: "16 MiB", "64 KB", else in bytes ("16777227 bytes").
fn limit(cap: u64) -> String {
    match cap {
        c if c >= 1 << 20 && c % (1 << 20) == 0 => format!("{} MiB", c >> 20),
        c if c >= 1 << 10 && c % (1 << 10) == 0 => format!("{} KB", c >> 10),
        c => format!("{c} bytes"),
    }
}

/// Why [`body_capped`] gave no body.
#[derive(Debug)]
enum Capped {
    /// The read failed (a broken connection): the download's failure.
    Read(String),
    /// The body is over the cap: not what the archive should send (a format error, as
    /// the wiki's oversized page is).
    TooBig(String),
}

impl Capped {
    /// As the error of a download of `url`.
    fn error(self, url: &str) -> Js5Error {
        match self {
            Capped::Read(e) => Js5Error::Http(format!("{url}: {e}")),
            Capped::TooBig(e) => Js5Error::Format(format!("{url}: {e}")),
        }
    }
}

/// The body of `resp`, if it is no more than `cap` bytes: refused at once when its
/// Content-Length says more, else read up to one byte past the cap.
fn body_capped(resp: ureq::Response, cap: u64) -> Result<Vec<u8>, Capped> {
    if let Some(n) = resp.header("Content-Length").and_then(|v| v.trim().parse::<u64>().ok()) {
        if n > cap {
            return Err(Capped::TooBig(format!("the download is {n} bytes, over the {} limit", limit(cap))));
        }
    }
    read_capped(resp.into_reader(), cap)
}

/// All of `r`, if it is no more than `cap` bytes; a longer body is an error, not cut
/// short.
fn read_capped(r: impl Read, cap: u64) -> Result<Vec<u8>, Capped> {
    let mut buf = Vec::new();
    r.take(cap + 1).read_to_end(&mut buf).map_err(|e| Capped::Read(e.to_string()))?;
    if buf.len() as u64 > cap {
        return Err(Capped::TooBig(format!("the download is larger than {}", limit(cap))));
    }
    Ok(buf)
}

/// Sort key of an ISO-8601 UTC timestamp: whole seconds, then the fraction padded so
/// "…:00Z" sorts before "…:00.5Z".
fn time_key(ts: &str) -> (String, String) {
    let ts = ts.trim_end_matches('Z');
    let (main, frac) = ts.split_once('.').unwrap_or((ts, ""));
    (main.to_string(), format!("{frac:0<9}"))
}

/// One cache from `caches.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheInfo {
    pub id: u32,
    /// The game build (`builds[0].major`), when listed.
    pub build: Option<u32>,
}

/// Whether OpenRS2 says cache `c` is incomplete: groups or indexes it could not get
/// (`valid_groups` < `groups`, `valid_indexes` < `indexes`), a damaged disk store or a
/// hidden cache. Missing map keys (`valid_keys` < `keys`) don't count: the archives read
/// here (config, sprites, fonts) have none. A field it doesn't list says nothing.
fn incomplete(c: &serde_json::Value) -> bool {
    let short = |valid: &str, all: &str| matches!((c[valid].as_u64(), c[all].as_u64()), (Some(v), Some(a)) if v < a);
    short("valid_groups", "groups")
        || short("valid_indexes", "indexes")
        || c["disk_store_valid"] == false
        || c["hidden"] == true
}

/// The newest complete `oldschool`/`live` cache in OpenRS2's `caches.json` (see
/// [`incomplete`]); only when none is complete, the newest one.
pub fn latest_cache(caches_json: &str) -> Result<CacheInfo, Js5Error> {
    let v: serde_json::Value =
        serde_json::from_str(caches_json).map_err(|e| format_err(format!("caches.json: {e}")))?;
    let caches = v.as_array().ok_or_else(|| format_err("caches.json is not a list"))?;
    caches
        .iter()
        .filter(|c| c["game"] == "oldschool" && c["environment"] == "live")
        .filter_map(|c| {
            let id = u32::try_from(c["id"].as_u64()?).ok()?;
            let build = c["builds"][0]["major"].as_u64().and_then(|b| u32::try_from(b).ok());
            Some(((!incomplete(c), time_key(c["timestamp"].as_str()?)), CacheInfo { id, build }))
        })
        .max_by(|a, b| a.0.cmp(&b.0).then(a.1.id.cmp(&b.1.id)))
        .map(|(_, c)| c)
        .ok_or_else(|| format_err("caches.json lists no oldschool live cache"))
}

/// The id of the newest `oldschool`/`live` cache in OpenRS2's `caches.json`.
pub fn latest_cache_id(caches_json: &str) -> Result<u32, Js5Error> {
    latest_cache(caches_json).map(|c| c.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client refuses a plain-http URL before connecting to anything.
    #[test]
    fn the_client_is_https_only() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let r = OpenRs2::new().get(&format!("http://127.0.0.1:{port}/x"), Body::CachesJson, &Validators::default());
        assert!(matches!(r, Err(Js5Error::Http(_))), "{r:?}");
        assert!(listener.accept().is_err(), "the client connected over plain http");
    }

    /// A group whose bytes don't match the reference table's CRC is refused before it is
    /// decoded; the 2-byte version trailer is not part of the CRC.
    #[test]
    fn a_group_with_the_wrong_crc_is_refused() {
        for kind in [0, 2] {
            let c = crate::testutil::container(kind, b"group bytes");
            let crc = crc32fast::hash(&c);
            assert_eq!(check_crc(&c, crc ^ 1, 7), Err(Js5Error::Crc { group: 7 }), "type {kind}");
            assert_eq!(check_crc(&c, crc, 7), Ok(()), "type {kind}");
            let mut versioned = c.clone();
            versioned.extend([0, 5]);
            assert_eq!(check_crc(&versioned, crc, 7), Ok(()), "type {kind}, with a version");
        }
        assert!(Js5Error::Crc { group: 7 }.to_string().contains("group 7"));
    }

    /// A one-shot local HTTP server: answers the first request with `response` (then
    /// holds the connection open for up to 10 s) and hands back the request's head.
    fn serve(response: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/caches.json", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            let _ = tx.send(head);
            std::thread::sleep(Duration::from_secs(10));
        });
        (url, rx)
    }

    fn local() -> OpenRs2 {
        OpenRs2 { agent: agent(false) }
    }

    /// Each download has its own cap: the cache list a few times its size, a container
    /// the largest group with its header and version trailer.
    #[test]
    fn each_download_has_its_own_cap() {
        assert_eq!(Body::CachesJson.cap(), 8 << 20);
        assert_eq!(Body::Container.cap(), MAX_GROUP as u64 + 9 + 2);
    }

    /// A body the server says is over the cap is refused at once, before any of it is
    /// read (this server never sends it).
    #[test]
    fn a_declared_length_over_the_cap_is_refused_before_reading() {
        let (url, _rx) = serve("HTTP/1.1 200 OK\r\nContent-Length: 16777228\r\n\r\n");
        let started = std::time::Instant::now();
        let e = local().get(&url, Body::Container, &Validators::default()).unwrap_err();
        // A format error, as the wiki's oversized page is, naming the real cap (Task 5
        // Minor 2): 16 MiB and the header and trailer.
        assert!(matches!(&e, Js5Error::Format(m) if m.contains("16777228 bytes") && m.contains("over the 16777227 bytes limit")), "{e:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "waited for a body: {:?}", started.elapsed());
    }

    /// Task 5 Minor 4: a body sent without a Content-Length (chunked) that runs past the
    /// cap is refused once one byte past it is read, through the same path.
    #[test]
    fn a_chunked_body_over_the_cap_is_refused() {
        let (url, _rx) = serve("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nb\r\n01234567890\r\n0\r\n\r\n");
        let resp = local().call(&url, &Validators::default()).unwrap();
        assert!(resp.header("Content-Length").is_none());
        let e = body_capped(resp, 10).unwrap_err();
        assert!(matches!(&e, Capped::TooBig(m) if m.contains("larger than 10 bytes")), "{e:?}");
        let (url, _rx) = serve("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\na\r\n0123456789\r\n0\r\n\r\n");
        let resp = local().call(&url, &Validators::default()).unwrap();
        assert_eq!(body_capped(resp, 10).unwrap(), b"0123456789", "up to the cap is read whole");
    }

    /// Task 5 Minor 2: the cache list is JSON text: bytes that aren't UTF-8 are refused, as
    /// the wiki's page is, not read with replacement characters.
    #[test]
    fn a_cache_list_that_is_not_utf8_is_refused() {
        let e = list_text("x/caches.json", vec![b'[', 0xff, b']']).unwrap_err();
        assert!(matches!(&e, Js5Error::Format(m) if m.contains("x/caches.json") && m.contains("not UTF-8")), "{e:?}");
        assert_eq!(list_text("x", b"[]".to_vec()).unwrap(), "[]");
    }

    /// A cap is said as it is: whole MiB or KB, else in bytes.
    #[test]
    fn caps_are_said_exactly() {
        assert_eq!(limit(8 << 20), "8 MiB");
        assert_eq!(limit(64 << 10), "64 KB");
        assert_eq!(limit((16 << 20) + 11), "16777227 bytes");
        assert_eq!(limit(10), "10 bytes");
    }

    /// The cache list is asked for with the validators of the last one: a 304 is "not
    /// changed"; a server that ignores them sends the list, read as usual.
    #[test]
    fn the_cache_list_is_asked_for_conditionally() {
        let last = Validators { etag: Some("\"abc\"".into()), last_modified: Some("Wed, 16 Dec 2026 11:45:05 GMT".into()) };
        let (url, rx) = serve("HTTP/1.1 304 Not Modified\r\nETag: \"abc\"\r\n\r\n");
        assert_eq!(local().caches_json_at(&url, &last).unwrap(), CachesJson::NotModified);
        let head = rx.recv().unwrap().to_ascii_lowercase();
        assert!(head.contains("if-none-match: \"abc\"\r\n"), "{head}");
        assert!(head.contains("if-modified-since: wed, 16 dec 2026 11:45:05 gmt\r\n"), "{head}");

        let (url, _rx) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nETag: W/\"def\"\r\nLast-Modified: Thu, 17 Dec 2026 08:00:00 GMT\r\n\r\n[]");
        let fresh = Validators { etag: Some("W/\"def\"".into()), last_modified: Some("Thu, 17 Dec 2026 08:00:00 GMT".into()) };
        assert_eq!(local().caches_json_at(&url, &last).unwrap(), CachesJson::Changed { json: "[]".into(), validators: fresh });

        // OpenRS2 today: neither header, the list every time.
        let (url, rx) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]");
        let r = local().caches_json_at(&url, &Validators::default()).unwrap();
        assert_eq!(r, CachesJson::Changed { json: "[]".into(), validators: Validators::default() });
        let head = rx.recv().unwrap().to_ascii_lowercase();
        assert!(!head.contains("if-none-match") && !head.contains("if-modified-since"), "nothing to ask with: {head}");
    }

    /// A 304 to a request that asked nothing conditionally is not taken as "not changed".
    #[test]
    fn an_unasked_not_modified_is_an_error() {
        let (url, _rx) = serve("HTTP/1.1 304 Not Modified\r\n\r\n");
        let e = local().caches_json_at(&url, &Validators::default()).unwrap_err();
        assert!(e.to_string().contains("304"), "{e}");
    }

    /// Only a validator that can go back into a header line is kept.
    #[test]
    fn validators_with_line_breaks_are_not_kept() {
        assert_eq!(header_value(Some("\"abc\"")), Some("\"abc\"".into()));
        assert_eq!(header_value(Some("a\nb")), None);
        assert_eq!(header_value(Some("")), None);
        assert_eq!(header_value(None), None);
    }

    /// A body over the cap is an error, not cut short silently.
    #[test]
    fn a_body_over_the_cap_is_refused() {
        let e = read_capped(&[0u8; 11][..], 10).unwrap_err();
        assert!(matches!(&e, Capped::TooBig(m) if m.contains("larger")), "{e:?}");
        assert_eq!(read_capped(&[1u8; 10][..], 10).unwrap(), vec![1u8; 10], "up to the cap is read whole");
    }

    #[test]
    fn user_agent_names_the_app_version_and_project() {
        assert_eq!(USER_AGENT, format!("bankstander/{} (OSRS settings editor)", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn latest_cache_id_picks_newest_oldschool_live() {
        let json = r#"[
            {"id": 10, "game": "oldschool", "environment": "live", "timestamp": "2026-11-01T00:00:00Z"},
            {"id": 11, "game": "oldschool", "environment": "live", "timestamp": "2026-11-18T00:00:00Z"},
            {"id": 12, "game": "oldschool", "environment": "live", "timestamp": "2026-11-18T00:00:00.5Z"},
            {"id": 13, "game": "oldschool", "environment": "live", "timestamp": null},
            {"id": 20, "game": "runescape", "environment": "live", "timestamp": "2026-11-30T00:00:00Z"},
            {"id": 30, "game": "oldschool", "environment": "beta", "timestamp": "2026-12-01T00:00:00Z"}
        ]"#;
        assert_eq!(latest_cache_id(json).unwrap(), 12);
        assert!(latest_cache_id("[]").is_err(), "no oldschool/live cache");
        assert!(latest_cache_id("{").is_err(), "not JSON");
    }

    /// A list shaped as OpenRS2's (fields as `caches.json` lists them, Dec 2026).
    const CACHES: &str = include_str!("../tests/fixtures/caches.json");

    /// The newest complete oldschool/live cache is chosen: one with groups or indexes
    /// missing, a damaged disk store, or hidden is passed over (map keys don't count: the
    /// archives used here have none).
    #[test]
    fn latest_cache_prefers_the_newest_complete_one() {
        assert_eq!(latest_cache(CACHES).unwrap(), CacheInfo { id: 2807, build: Some(243) });
    }

    /// With no complete cache listed, the newest is still used (its groups may be there);
    /// a list without the completeness fields counts as complete.
    #[test]
    fn latest_cache_falls_back_to_the_newest_incomplete_one() {
        let json = r#"[
            {"id": 7, "game": "oldschool", "environment": "live", "timestamp": "2026-11-01T00:00:00Z", "valid_groups": 9, "groups": 10},
            {"id": 8, "game": "oldschool", "environment": "live", "timestamp": "2026-11-02T00:00:00Z", "valid_groups": 8, "groups": 10}
        ]"#;
        assert_eq!(latest_cache_id(json).unwrap(), 8);
        let mixed = r#"[
            {"id": 7, "game": "oldschool", "environment": "live", "timestamp": "2026-11-01T00:00:00Z"},
            {"id": 8, "game": "oldschool", "environment": "live", "timestamp": "2026-11-02T00:00:00Z", "valid_groups": 8, "groups": 10}
        ]"#;
        assert_eq!(latest_cache_id(mixed).unwrap(), 7, "no fields: complete as far as is known");
    }

    #[test]
    fn latest_cache_reads_the_build() {
        let json = r#"[
            {"id": 2777, "game": "oldschool", "environment": "live", "builds": [{"major": 243, "minor": null}], "timestamp": "2026-11-25T15:23:27.579092Z"},
            {"id": 2778, "game": "oldschool", "environment": "live", "builds": [{"major": 243, "minor": null}], "timestamp": "2026-12-01T10:15:04.855284Z"},
            {"id": 2779, "game": "oldschool", "environment": "live", "builds": [], "timestamp": "2026-11-01T00:00:00Z"}
        ]"#;
        assert_eq!(latest_cache(json).unwrap(), CacheInfo { id: 2778, build: Some(243) });
        let no_build = r#"[{"id": 5, "game": "oldschool", "environment": "live", "timestamp": "2026-11-01T00:00:00Z"}]"#;
        assert_eq!(latest_cache(no_build).unwrap(), CacheInfo { id: 5, build: None });
    }
}
