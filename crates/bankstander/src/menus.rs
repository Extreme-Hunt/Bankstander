//! The game's item and NPC menus on disk: read in the background at start-up, then
//! checked against OpenRS2's newest cache at most once a day ([`CHECK_EVERY`]). A newer
//! cache is offered, never downloaded unasked ("Update menus"); "Refresh menus" always
//! rebuilds. The index and the last check live in `<cache dir>/menus` (earlier versions
//! kept them with the fonts, see [`moved_dir`]), and never in the repo or APK.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use osrs_menus::{MenuError, MenuIndex};
use osrs_sync::{Report, ReportLine};

use crate::app::count_label;

/// The menus' folder in the cache folder `cache_dir`.
pub fn menus_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("menus")
}

/// [`menus_dir`], after moving into it the menus earlier versions kept in the fonts
/// folder (once: a file the menus folder already has stays, so nothing is downloaded
/// again). A move that fails is logged; the menus are then built afresh when asked.
pub fn moved_dir(cache_dir: &Path) -> PathBuf {
    let (dir, old) = (menus_dir(cache_dir), crate::fonts::fonts_dir(cache_dir));
    for (new, was) in [(osrs_menus::index_path(&dir), osrs_menus::index_path(&old)), (dir.join(CHECKED_FILE), old.join(CHECKED_FILE))] {
        if new.exists() || !was.is_file() {
            continue;
        }
        let name = new.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::rename(&was, &new)) {
            Ok(()) => log::info!("{name} moved to the menus folder"),
            Err(e) => log::warn!("moving {name} to the menus folder failed: {e}"),
        }
    }
    dir
}

/// Where the background jobs get `caches.json` and the index: OpenRS2 (tests swap in
/// their own).
#[derive(Clone, Copy)]
pub struct Source {
    pub caches_json: fn() -> Result<String, MenuError>,
    pub build: fn(&str) -> Result<MenuIndex, MenuError>,
}

impl Source {
    pub const OPENRS2: Source = Source { caches_json: osrs_menus::fetch_caches_json, build: osrs_menus::fetch_index_with };
}

/// What a finished check or refresh did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refreshed {
    /// The saved index is from the newest cache.
    UpToDate,
    /// A newer cache (this id) is out; nothing was downloaded but the list.
    Available(u32),
    /// A new index, already saved.
    Built(MenuIndex),
}

/// The start-up check asks OpenRS2 at most this often (its cache list is ~1.4 MB).
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The file that keeps the last check: `<seconds since 1970> <newest cache id>`.
const CHECKED_FILE: &str = "menus-checked.txt";

/// The last check: when it was, and the newest cache it found.
fn last_check(dir: &Path) -> Option<(SystemTime, u32)> {
    let text = std::fs::read_to_string(dir.join(CHECKED_FILE)).ok()?;
    let (secs, id) = text.trim().split_once(' ')?;
    Some((UNIX_EPOCH + Duration::from_secs(secs.parse().ok()?), id.parse().ok()?))
}

/// Keeps a check's time and finding (best effort: without it the next start checks again).
fn note_check(dir: &Path, now: SystemTime, newest: u32) {
    let secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Err(e) = osrs_sync::write_atomic(&dir.join(CHECKED_FILE), format!("{secs} {newest}\n").as_bytes()) {
        log::warn!("noting the menus check: {e}");
    }
}

/// Why a check or refresh failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// It failed at the check (reading `caches.json`), before anything was built.
    pub at_check: bool,
    pub message: String,
}

impl Failed {
    fn check(message: String) -> Failed {
        Failed { at_check: true, message }
    }

    /// A failure after the check, or of the job itself.
    pub fn other(message: String) -> Failed {
        Failed { at_check: false, message }
    }
}

/// A finished background job: the start-up check (`forced` false) or "Refresh menus".
#[derive(Debug)]
pub struct MenusJob {
    pub forced: bool,
    pub result: Result<Refreshed, Failed>,
}

/// The start-up check, on a background thread: is a newer cache than `saved`'s out?
/// Within [`CHECK_EVERY`] of the last check (kept in `dir`) the answer is that check's,
/// with nothing downloaded; otherwise `caches_json` is fetched. Nothing is built.
pub fn check(
    dir: &Path,
    saved: &MenuIndex,
    now: SystemTime,
    caches_json: impl FnOnce() -> Result<String, MenuError>,
) -> Result<Refreshed, Failed> {
    // A check from the future (the clock was turned back) is not trusted.
    let recent = last_check(dir).filter(|(at, _)| now.duration_since(*at).is_ok_and(|age| age < CHECK_EVERY));
    let newest = match recent {
        Some((_, id)) => id,
        None => {
            let failed = |e: MenuError| Failed::check(format!("Could not check for a newer cache: {e}"));
            let id = caches_json().and_then(|json| osrs_menus::newest_cache_id(&json)).map_err(failed)?;
            note_check(dir, now, id);
            id
        }
    };
    // The saved cache was the newest when it was built, so any other newest is newer.
    Ok(if newest == saved.cache_id { Refreshed::UpToDate } else { Refreshed::Available(newest) })
}

/// Writes `index` into `dir` (whole, with the app's one atomic write).
pub fn save_index(dir: &Path, index: &MenuIndex) -> std::io::Result<()> {
    osrs_sync::write_atomic(&osrs_menus::index_path(dir), &osrs_menus::index_bytes(index)?)
}

/// "Refresh menus" or "Update menus", on a background thread: builds the index from the
/// newest cache and saves it into `dir`. Any failure leaves the saved file as it was.
pub fn rebuild(
    dir: &Path,
    now: SystemTime,
    caches_json: impl FnOnce() -> Result<String, MenuError>,
    build: impl FnOnce(&str) -> Result<MenuIndex, MenuError>,
) -> Result<Refreshed, Failed> {
    let json = caches_json().map_err(|e| Failed::check(format!("Could not check for a newer cache: {e}")))?;
    let index = build(&json).map_err(|e| Failed::other(format!("Could not build the menus: {e}")))?;
    save_index(dir, &index).map_err(|e| Failed::other(format!("Could not save the menus: {e}")))?;
    note_check(dir, now, index.cache_id);
    Ok(Refreshed::Built(index))
}

/// "cache 2778 (build 243): 12 417 items, 4 912 NPCs"
fn describe(ix: &MenuIndex) -> String {
    let build = ix.build.map(|b| format!(" (build {b})")).unwrap_or_default();
    format!("cache {}{build}: {}, {}", ix.cache_id, count_label(ix.item_count(), "item"), count_label(ix.npc_count(), "NPC"))
}

/// One line for Settings: what menus are in use.
pub fn status(index: Option<&MenuIndex>) -> String {
    match index {
        Some(ix) => format!("Game menus from {}", describe(ix)),
        None => "Game menus not built yet; Refresh menus builds them (until then, options come from the swap file)".into(),
    }
}

/// The line offering a newer cache's menus, under the Menus row whose button then reads
/// "Update" ("Update menus").
pub fn offer(cache_id: u32) -> String {
    format!("Newer game menus are out (cache {cache_id}). Updating downloads a few MB.")
}

/// Did the start-up check fail to reach the server while menus were saved? That is
/// shown as a quiet note, not in Results (the menus in use are fine; offline is common).
pub fn unchecked(job: &MenusJob, had_index: bool) -> bool {
    !job.forced && had_index && matches!(&job.result, Err(f) if f.at_check)
}

/// The Results entry for a finished job, if it has anything to say: a quiet start-up
/// check that found nothing new, or that could not check (see [`unchecked`]), has not.
pub fn report(job: &MenusJob, had_index: bool) -> Option<(&'static str, Report)> {
    if unchecked(job, had_index) {
        return None;
    }
    let title = if job.forced { "Refresh menus" } else { "Update menus" };
    let mut rep = Report::default();
    match &job.result {
        // Offered in Settings, not reported.
        Ok(Refreshed::UpToDate | Refreshed::Available(_)) => return None,
        Ok(Refreshed::Built(ix)) => {
            rep.ok(format!("Built the game menus from {}", describe(ix)));
            if ix.skipped > 0 {
                rep.ok(format!("{} definitions could not be read and were left out.", ix.skipped));
            }
        }
        Err(e) => {
            // Not `Report::fail`: that would log it as well.
            rep.lines.push(ReportLine { ok: false, text: e.message.clone(), subject: None });
            let after = if had_index {
                format!("The current menus are kept; {title} tries again.")
            } else {
                format!("No game menus yet (options come from the swap file); {title} tries again.")
            };
            rep.ok(after);
            rep.failures = 1;
        }
    }
    Some((title, rep))
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_menus::ItemMenus;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bankstander-menus-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn index(cache_id: u32) -> MenuIndex {
        let lobster = ItemMenus::from_ops(["Eat", "", "", "", "Drop"], &[]);
        MenuIndex::from_parts(cache_id, Some(243), [("Lobster".into(), lobster)], [("Banker".into(), vec!["Bank".into()])])
    }

    fn caches(id: u32) -> String {
        format!(r#"[{{"id": {id}, "game": "oldschool", "environment": "live", "builds": [{{"major": 243}}], "timestamp": "2026-12-01T10:15:04Z"}}]"#)
    }

    /// The menus are kept in the cache's own `menus` folder. An upgrade finds them in
    /// `fonts`: they are moved, once (nothing is downloaded again), and a menus folder
    /// that already has them wins.
    #[test]
    fn menus_move_out_of_the_fonts_folder_once() {
        let root = scratch("move");
        let cache = root.join("cache");
        assert_eq!(menus_dir(&cache), cache.join("menus"));
        let old = crate::fonts::fonts_dir(&cache);
        save_index(&old, &index(2778)).unwrap();
        std::fs::write(old.join(CHECKED_FILE), "100 2778\n").unwrap();
        let dir = moved_dir(&cache);
        assert_eq!(dir, menus_dir(&cache));
        assert_eq!(osrs_menus::load_index(&dir).map(|ix| ix.cache_id), Some(2778), "moved, not downloaded again");
        assert_eq!(std::fs::read_to_string(dir.join(CHECKED_FILE)).unwrap(), "100 2778\n");
        assert!(!osrs_menus::index_path(&old).exists() && !old.join(CHECKED_FILE).exists(), "gone from fonts");
        save_index(&old, &index(1)).unwrap();
        assert_eq!(osrs_menus::load_index(&moved_dir(&cache)).map(|ix| ix.cache_id), Some(2778), "the menus folder's wins");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn hours(n: u64) -> Duration {
        Duration::from_secs(n * 60 * 60)
    }

    #[test]
    fn check_offers_a_newer_cache_and_never_builds() {
        let dir = scratch("check");
        let now = SystemTime::now();
        assert_eq!(check(&dir, &index(2778), now, || Ok(caches(2778))), Ok(Refreshed::UpToDate));
        let dir2 = scratch("check-newer");
        assert_eq!(check(&dir2, &index(2777), now, || Ok(caches(2778))), Ok(Refreshed::Available(2778)));
        assert!(osrs_menus::load_index(&dir2).is_none(), "nothing built");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// The cache list is fetched at most once a day; in between, the last check's
    /// finding is the answer, offline too.
    #[test]
    fn check_asks_at_most_once_a_day() {
        let dir = scratch("daily");
        let t = SystemTime::now();
        let never = || -> Result<String, MenuError> { panic!("asked again within the day") };
        assert_eq!(check(&dir, &index(2777), t, || Ok(caches(2778))), Ok(Refreshed::Available(2778)));
        assert_eq!(check(&dir, &index(2777), t + hours(23), never), Ok(Refreshed::Available(2778)), "remembered");
        assert_eq!(check(&dir, &index(2778), t + hours(1), never), Ok(Refreshed::UpToDate), "once built");
        assert_eq!(check(&dir, &index(2778), t + hours(25), || Ok(caches(2779))), Ok(Refreshed::Available(2779)));
        // A day later than that, and offline: the failure is a check failure.
        let e = check(&dir, &index(2778), t + hours(50), || Err(MenuError::Http("archive.openrs2.org: timed out".into()))).unwrap_err();
        assert!(e.at_check && e.message.starts_with("Could not check for a newer cache") && e.message.contains("timed out"), "{e:?}");
        // A check noted in the future (the clock went back) is not trusted.
        assert_eq!(check(&dir, &index(2778), t, || Ok(caches(2780))), Ok(Refreshed::Available(2780)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_builds_saves_and_counts_as_a_check() {
        let dir = scratch("rebuild");
        let now = SystemTime::now();
        let r = rebuild(&dir, now, || Ok(caches(2778)), |json| {
            assert!(json.contains("2778"), "built from the list just fetched");
            Ok(index(2778))
        });
        assert_eq!(r, Ok(Refreshed::Built(index(2778))));
        assert_eq!(osrs_menus::load_index(&dir), Some(index(2778)));
        let never = || -> Result<String, MenuError> { panic!("checked again") };
        assert_eq!(check(&dir, &index(2778), now + hours(2), never), Ok(Refreshed::UpToDate));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_rebuild_keeps_the_saved_index() {
        let dir = scratch("failed");
        save_index(&dir, &index(2777)).unwrap();
        let before = std::fs::read(dir.join("menus.json")).unwrap();
        let now = SystemTime::now();
        let e = rebuild(&dir, now, || Err(MenuError::Http("archive.openrs2.org: timed out".into())), |_| unreachable!()).unwrap_err();
        assert!(e.at_check);
        let e = e.message;
        assert!(e.starts_with("Could not check for a newer cache") && e.contains("timed out"), "{e}");
        let e = rebuild(&dir, now, || Ok(caches(2778)), |_| Err(MenuError::Format("item 3 is truncated".into()))).unwrap_err().message;
        assert!(e.starts_with("Could not build the menus") && e.contains("item 3"), "{e}");
        assert_eq!(std::fs::read(dir.join("menus.json")).unwrap(), before, "file untouched");
        // A save that fails (the atomic write's temp path is a directory) is a failure too.
        std::fs::create_dir(dir.join("menus.json.osrs-tmp")).unwrap();
        let e = rebuild(&dir, now, || Ok(caches(2778)), |_| Ok(index(2778))).unwrap_err().message;
        assert!(e.starts_with("Could not save the menus"), "{e}");
        assert_eq!(std::fs::read(dir.join("menus.json")).unwrap(), before, "file untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_and_results_lines() {
        assert_eq!(status(None), "Game menus not built yet; Refresh menus builds them (until then, options come from the swap file)");
        assert_eq!(status(Some(&index(2778))), "Game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC");
        let built = MenusJob { forced: false, result: Ok(Refreshed::Built(index(2778))) };
        let (title, rep) = report(&built, true).unwrap();
        assert_eq!(title, "Update menus");
        assert_eq!(rep.failures, 0);
        assert_eq!(rep.lines[0].text, "Built the game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC");
        assert!(report(&MenusJob { forced: false, result: Ok(Refreshed::UpToDate) }, true).is_none(), "quiet");
        assert!(report(&MenusJob { forced: false, result: Ok(Refreshed::Available(2779)) }, true).is_none(), "offered, not reported");
        assert_eq!(offer(2779), "Newer game menus are out (cache 2779). Updating downloads a few MB.");
        let failed = MenusJob { forced: true, result: Err(Failed::other("Could not build the menus: boom".into())) };
        let (title, rep) = report(&failed, true).unwrap();
        assert_eq!(title, "Refresh menus");
        assert_eq!(rep.failures, 1);
        assert!(!rep.lines[0].ok && rep.lines[0].text.contains("boom"));
        assert_eq!(rep.lines[1].text, "The current menus are kept; Refresh menus tries again.");
        let (_, rep) = report(&failed, false).unwrap();
        assert_eq!(rep.lines[1].text, "No game menus yet (options come from the swap file); Refresh menus tries again.");
    }

    #[test]
    fn failed_start_up_check_is_quiet_only_with_saved_menus() {
        let check = Failed { at_check: true, message: "Could not check for a newer cache: offline".into() };
        let quiet = MenusJob { forced: false, result: Err(check.clone()) };
        assert!(report(&quiet, true).is_none(), "start-up, menus saved: no Results entry");
        assert!(unchecked(&quiet, true));
        assert_eq!(report(&quiet, false).unwrap().1.failures, 1, "no menus: reported");
        assert!(!unchecked(&quiet, false));
        let forced = MenusJob { forced: true, result: Err(check) };
        assert_eq!(report(&forced, true).unwrap().1.failures, 1, "Refresh menus: reported");
        let build = MenusJob { forced: false, result: Err(Failed { at_check: false, message: "Could not build the menus: x".into() }) };
        assert_eq!(report(&build, true).unwrap().1.failures, 1, "a failed build: reported");
        assert!(!unchecked(&build, true));
    }
}
