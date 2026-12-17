//! Downloads from the OpenRS2 archive (archive.openrs2.org): the cache list and single
//! groups of a cache, decoded from their JS5 containers.

use std::io::Read;
use std::time::Duration;

use crate::{decode_container, format_err, GroupInfo, Js5Error};

/// `bankstander/<version> (OSRS settings editor)`: the app, its version and what it is
/// (it has no public URL), and no personal data.
pub const USER_AGENT: &str = concat!("bankstander/", env!("CARGO_PKG_VERSION"), " (OSRS settings editor)");
const ARCHIVE: &str = "https://archive.openrs2.org";
/// No single download here is near this (`caches.json` is about 1.5 MB, the largest
/// group a few MB); it guards against a runaway body.
const MAX_BODY: u64 = 64 << 20;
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

impl OpenRs2 {
    pub fn new() -> OpenRs2 {
        let agent = ureq::AgentBuilder::new()
            .https_only(true)
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .timeout(DEADLINE)
            .user_agent(USER_AGENT)
            .build();
        OpenRs2 { agent }
    }

    fn get(&self, url: &str) -> Result<Vec<u8>, Js5Error> {
        let resp = self.agent.get(url).call().map_err(|e| Js5Error::Http(format!("{url}: {e}")))?;
        read_capped(resp.into_reader(), MAX_BODY).map_err(|e| Js5Error::Http(format!("{url}: {e}")))
    }

    /// The archive's list of caches.
    pub fn caches_json(&self) -> Result<String, Js5Error> {
        Ok(String::from_utf8_lossy(&self.get(&format!("{ARCHIVE}/caches.json"))?).into_owned())
    }

    fn container(&self, cache_id: u32, archive: u32, group: u32) -> Result<Vec<u8>, Js5Error> {
        self.get(&format!("{ARCHIVE}/caches/runescape/{cache_id}/archives/{archive}/groups/{group}.dat"))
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

/// All of `r`, if it is no more than `cap` bytes; a longer body is an error, not cut
/// short.
fn read_capped(r: impl Read, cap: u64) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    r.take(cap + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > cap {
        let limit = if cap >= 1 << 20 { format!("{} MiB", cap >> 20) } else { format!("{cap} bytes") };
        return Err(format!("the download is larger than {limit}"));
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
        let r = OpenRs2::new().get(&format!("http://127.0.0.1:{port}/x"));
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

    /// A body over the cap is an error, not cut short silently.
    #[test]
    fn a_body_over_the_cap_is_refused() {
        let e = read_capped(&[0u8; 11][..], 10).unwrap_err();
        assert!(e.contains("larger"), "{e}");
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
