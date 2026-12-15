//! Downloads from the OpenRS2 archive (archive.openrs2.org): the cache list and single
//! groups of a cache, decoded from their JS5 containers.

use std::io::Read;
use std::time::Duration;

use crate::{decode_container, format_err, Js5Error};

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
        let mut buf = Vec::new();
        resp.into_reader()
            .take(MAX_BODY)
            .read_to_end(&mut buf)
            .map_err(|e| Js5Error::Http(format!("{url}: {e}")))?;
        Ok(buf)
    }

    /// The archive's list of caches.
    pub fn caches_json(&self) -> Result<String, Js5Error> {
        Ok(String::from_utf8_lossy(&self.get(&format!("{ARCHIVE}/caches.json"))?).into_owned())
    }

    /// Group `group` of index `archive` (255 for reference tables) of cache `cache_id`,
    /// decompressed.
    pub fn group(&self, cache_id: u32, archive: u32, group: u32) -> Result<Vec<u8>, Js5Error> {
        let url = format!("{ARCHIVE}/caches/runescape/{cache_id}/archives/{archive}/groups/{group}.dat");
        decode_container(&self.get(&url)?)
    }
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

/// The newest `oldschool`/`live` cache in OpenRS2's `caches.json`.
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
            Some((time_key(c["timestamp"].as_str()?), CacheInfo { id, build }))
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
