//! The game's item and NPC menus on disk: loaded at start-up, checked in the background
//! for a newer cache (and rebuilt if there is one), rebuilt by "Refresh menus". The
//! index lives in `<cache dir>/fonts`, beside the fonts, and never in the repo or APK.

use std::path::{Path, PathBuf};

use osrs_menus::{MenuError, MenuIndex};
use osrs_sync::{Report, ReportLine};

use crate::app::count_label;

pub fn menus_dir(cache_dir: &Path) -> PathBuf {
    crate::fonts::fonts_dir(cache_dir)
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
    /// A new index, already saved.
    Built(MenuIndex),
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

/// Runs on a background thread. Unless `forced`, a saved index from the newest cache
/// is kept as it is; otherwise the index is built from that cache and saved into
/// `dir`. Any failure leaves the saved file as it was.
pub fn refresh(
    dir: &Path,
    saved: Option<&MenuIndex>,
    forced: bool,
    caches_json: impl FnOnce() -> Result<String, MenuError>,
    build: impl FnOnce(&str) -> Result<MenuIndex, MenuError>,
) -> Result<Refreshed, Failed> {
    let json = caches_json().map_err(|e| Failed::check(format!("Checking for a newer cache failed: {e}")))?;
    if let Some(saved) = saved.filter(|_| !forced) {
        if !osrs_menus::newer_build_available(saved, &json) {
            return Ok(Refreshed::UpToDate);
        }
    }
    let index = build(&json).map_err(|e| Failed::other(format!("Building the menus failed: {e}")))?;
    osrs_menus::save_index(dir, &index).map_err(|e| Failed::other(format!("Saving the menus failed: {e}")))?;
    Ok(Refreshed::Built(index))
}

/// "cache 2778 (build 243): 12 417 items, 4 912 NPCs"
fn describe(ix: &MenuIndex) -> String {
    let build = ix.build.map(|b| format!(" (build {b})")).unwrap_or_default();
    format!("cache {}{build}: {}, {}", ix.cache_id, count_label(ix.item_count(), "item"), count_label(ix.npc_count(), "NPC"))
}

/// One line for the Sync screen: what menus are in use.
pub fn status(index: Option<&MenuIndex>) -> String {
    match index {
        Some(ix) => format!("Game menus from {}", describe(ix)),
        None => "Game menus not built yet (options come from the swap file)".into(),
    }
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
    let line = |ok, text: String| ReportLine { ok, text, subject: None };
    let mut rep = Report::default();
    match &job.result {
        Ok(Refreshed::UpToDate) => return None,
        Ok(Refreshed::Built(ix)) => {
            rep.lines.push(line(true, format!("Built the game menus from {}", describe(ix))));
            if ix.skipped > 0 {
                rep.lines.push(line(true, format!("{} definitions could not be read and were left out.", ix.skipped)));
            }
        }
        Err(e) => {
            rep.lines.push(line(false, e.message.clone()));
            let after = if had_index {
                "The current menus are kept."
            } else {
                "No game menus yet: options come from the swap file."
            };
            rep.lines.push(line(true, after.into()));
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

    #[test]
    fn up_to_date_index_is_kept_unless_forced() {
        let dir = scratch("uptodate");
        let saved = index(2778);
        let never = |_: &str| -> Result<MenuIndex, MenuError> { panic!("must not build") };
        assert_eq!(refresh(&dir, Some(&saved), false, || Ok(caches(2778)), never), Ok(Refreshed::UpToDate));
        assert!(!dir.exists(), "nothing written");
        let r = refresh(&dir, Some(&saved), true, || Ok(caches(2778)), |_| Ok(index(2778))).unwrap();
        assert_eq!(r, Refreshed::Built(index(2778)), "forced: built again");
        assert_eq!(osrs_menus::load_index(&dir), Some(index(2778)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_cache_or_no_index_builds_and_saves() {
        let dir = scratch("newer");
        let r = refresh(&dir, Some(&index(2777)), false, || Ok(caches(2778)), |json| {
            assert!(json.contains("2778"), "built from the list just fetched");
            Ok(index(2778))
        });
        assert_eq!(r, Ok(Refreshed::Built(index(2778))));
        assert_eq!(osrs_menus::load_index(&dir).unwrap().cache_id, 2778);
        let dir2 = scratch("first");
        assert_eq!(refresh(&dir2, None, false, || Ok(caches(5)), |_| Ok(index(5))), Ok(Refreshed::Built(index(5))));
        assert!(osrs_menus::load_index(&dir2).is_some());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn failed_refresh_keeps_the_saved_index() {
        let dir = scratch("failed");
        osrs_menus::save_index(&dir, &index(2777)).unwrap();
        let before = std::fs::read(dir.join("menus.json")).unwrap();
        let e = refresh(&dir, Some(&index(2777)), false, || Err(MenuError::Http("archive.openrs2.org: timed out".into())), |_| {
            unreachable!()
        })
        .unwrap_err();
        assert!(e.at_check);
        let e = e.message;
        assert!(e.starts_with("Checking for a newer cache failed") && e.contains("timed out"), "{e}");
        let e = refresh(&dir, Some(&index(2777)), true, || Ok(caches(2778)), |_| Err(MenuError::Format("item 3 is truncated".into())))
            .unwrap_err().message;
        assert!(e.starts_with("Building the menus failed") && e.contains("item 3"), "{e}");
        assert_eq!(std::fs::read(dir.join("menus.json")).unwrap(), before, "file untouched");
        // A save that fails (the temp path is a directory) is a failure too.
        std::fs::create_dir(dir.join("menus.json.tmp")).unwrap();
        let e = refresh(&dir, None, true, || Ok(caches(2778)), |_| Ok(index(2778))).unwrap_err().message;
        assert!(e.starts_with("Saving the menus failed"), "{e}");
        assert_eq!(std::fs::read(dir.join("menus.json")).unwrap(), before, "file untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_and_results_lines() {
        assert_eq!(status(None), "Game menus not built yet (options come from the swap file)");
        assert_eq!(status(Some(&index(2778))), "Game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC");
        let built = MenusJob { forced: false, result: Ok(Refreshed::Built(index(2778))) };
        let (title, rep) = report(&built, true).unwrap();
        assert_eq!(title, "Update menus");
        assert_eq!(rep.failures, 0);
        assert_eq!(rep.lines[0].text, "Built the game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC");
        assert!(report(&MenusJob { forced: false, result: Ok(Refreshed::UpToDate) }, true).is_none(), "quiet");
        let failed = MenusJob { forced: true, result: Err(Failed::other("Building the menus failed: boom".into())) };
        let (title, rep) = report(&failed, true).unwrap();
        assert_eq!(title, "Refresh menus");
        assert_eq!(rep.failures, 1);
        assert!(!rep.lines[0].ok && rep.lines[0].text.contains("boom"));
        assert_eq!(rep.lines[1].text, "The current menus are kept.");
        let (_, rep) = report(&failed, false).unwrap();
        assert_eq!(rep.lines[1].text, "No game menus yet: options come from the swap file.");
    }

    #[test]
    fn failed_start_up_check_is_quiet_only_with_saved_menus() {
        let check = Failed { at_check: true, message: "Checking for a newer cache failed: offline".into() };
        let quiet = MenusJob { forced: false, result: Err(check.clone()) };
        assert!(report(&quiet, true).is_none(), "start-up, menus saved: no Results entry");
        assert!(unchecked(&quiet, true));
        assert_eq!(report(&quiet, false).unwrap().1.failures, 1, "no menus: reported");
        assert!(!unchecked(&quiet, false));
        let forced = MenusJob { forced: true, result: Err(check) };
        assert_eq!(report(&forced, true).unwrap().1.failures, 1, "Refresh menus: reported");
        let build = MenusJob { forced: false, result: Err(Failed { at_check: false, message: "Building the menus failed: x".into() }) };
        assert_eq!(report(&build, true).unwrap().1.failures, 1, "a failed build: reported");
        assert!(!unchecked(&build, true));
    }
}
