//! The RuneScape fonts on disk: loaded at start-up, rebuilt by "Refresh fonts".
//! They live in `<cache dir>/fonts`, beside the item-list cache, and never in the repo
//! or the APK.

use std::path::{Path, PathBuf};

use osrs_fonts::{Face, FontError};

/// RuneScape fonts built on the device (Task 10c); `None` uses Noto Sans.
#[derive(Debug, Clone, Default)]
pub struct RsFonts {
    pub plain11: Option<Vec<u8>>,
    pub plain12: Option<Vec<u8>>,
    pub bold12: Option<Vec<u8>>,
}

impl RsFonts {
    /// How many of the faces are present.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        [&self.plain11, &self.plain12, &self.bold12].iter().filter(|f| f.is_some()).count()
    }

    /// Whether the faces the text roles use (Plain 11, Plain 12, Bold 12) are all there
    /// and parse: only then can "Font: RuneScape" apply.
    pub fn usable(&self) -> bool {
        [&self.plain11, &self.plain12, &self.bold12].iter().all(|f| f.as_deref().is_some_and(osrs_fonts::font_parses))
    }
}

pub fn fonts_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("fonts")
}

pub fn to_rs_fonts(fonts: Vec<(Face, Vec<u8>)>) -> RsFonts {
    let mut rs = RsFonts::default();
    for (face, bytes) in fonts {
        let slot = match face {
            Face::Plain11 => &mut rs.plain11,
            Face::Plain12 => &mut rs.plain12,
            Face::Bold12 => &mut rs.bold12,
        };
        *slot = Some(bytes);
    }
    rs
}

/// The saved fonts (missing or broken faces fall back).
pub fn load(dir: &Path) -> RsFonts {
    to_rs_fonts(osrs_fonts::load_fonts(dir))
}

/// Whether any face in use was saved by an older build of `osrs_fonts` (none built: no).
pub fn outdated(rs: &RsFonts) -> bool {
    [&rs.plain11, &rs.plain12, &rs.bold12].into_iter().flatten().any(|b| !osrs_fonts::is_current(b))
}

/// The faces a refresh built, or why it failed.
pub type Built = Result<Vec<(Face, Vec<u8>)>, RefreshError>;

/// Downloads and builds the faces (OpenRS2; tests swap in their own).
pub type Fetch = fn() -> Result<Vec<(Face, Vec<u8>)>, FontError>;

/// A failed refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshError {
    pub message: String,
    /// True when every font file on disk is as it was before the refresh.
    pub kept: bool,
}

/// Runs `fetch` (on a background thread) and saves what it built into `dir`. A failed
/// fetch writes nothing, so the fonts already there stay as they were; a failed save
/// says whether any file had already been replaced.
pub fn refresh(
    dir: &Path,
    fetch: impl FnOnce() -> Result<Vec<(Face, Vec<u8>)>, FontError>,
) -> Result<Vec<(Face, Vec<u8>)>, RefreshError> {
    let fonts =
        fetch().map_err(|e| RefreshError { message: format!("Could not build the fonts: {e}"), kept: true })?;
    save_fonts(dir, &fonts).map_err(|(e, replaced_some)| RefreshError {
        message: format!("Could not save the fonts: {e}"),
        kept: !replaced_some,
    })?;
    Ok(fonts)
}

/// Writes one file per face into `dir`, all or nothing as far as it can: every face is
/// first written whole to a temp file (with the app's one atomic write: synced before
/// it is renamed), and only when all are written are they renamed into place. Temp
/// files are removed on any error, which says whether a face had been replaced.
fn save_fonts(dir: &Path, fonts: &[(Face, Vec<u8>)]) -> Result<(), (std::io::Error, bool)> {
    let paths: Vec<PathBuf> = fonts.iter().map(|(face, _)| osrs_fonts::font_path(dir, *face)).collect();
    let tmps: Vec<PathBuf> = paths.iter().map(|p| PathBuf::from(format!("{}.tmp", p.display()))).collect();
    let remove_tmps = || {
        for t in &tmps {
            let _ = std::fs::remove_file(t);
        }
    };
    for ((_, bytes), tmp) in fonts.iter().zip(&tmps) {
        if let Err(e) = osrs_sync::write_atomic(tmp, bytes) {
            remove_tmps();
            return Err((e, false));
        }
    }
    for (i, (tmp, path)) in tmps.iter().zip(&paths).enumerate() {
        if let Err(e) = std::fs::rename(tmp, path) {
            remove_tmps();
            return Err((e, i > 0));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bankstander-fonts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_file())
            .map(|p| {
                (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap())
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn failed_refresh_keeps_existing_fonts() {
        let dir = scratch("failed");
        let good: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, format!("font {f:?}").into_bytes())).collect();
        save_fonts(&dir, &good).unwrap();
        let before = snapshot(&dir);
        let r = refresh(&dir, || Err(FontError::Http("archive.openrs2.org: timed out".into())));
        let e = r.unwrap_err();
        assert!(e.message.contains("timed out") && e.kept, "{e:?}");
        assert_eq!(snapshot(&dir), before, "files byte-identical");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_save_keeps_existing_fonts_and_says_so() {
        let dir = scratch("save-failed");
        let good: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, format!("font {f:?}").into_bytes())).collect();
        save_fonts(&dir, &good).unwrap();
        // A directory where the Bold 12 temp file would go: that write fails.
        std::fs::create_dir(dir.join("RuneScape-Bold-12.ttf.tmp")).unwrap();
        let before = snapshot(&dir);
        let built: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, b"new".to_vec())).collect();
        let e = refresh(&dir, || Ok(built)).unwrap_err();
        assert!(e.message.starts_with("Could not save the fonts") && e.kept, "{e:?}");
        assert_eq!(snapshot(&dir), before, "files byte-identical, no temp files");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn successful_refresh_saves_every_face() {
        let dir = scratch("ok");
        let built: Vec<(Face, Vec<u8>)> = vec![(Face::Bold12, b"new".to_vec())];
        assert_eq!(refresh(&dir, || Ok(built.clone())).unwrap(), built);
        assert_eq!(std::fs::read(dir.join("RuneScape-Bold-12.ttf")).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A write that fails partway replaces nothing and leaves no temp file.
    #[test]
    fn save_writes_all_or_nothing() {
        let dir = scratch("atomic");
        let old: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, format!("old {f:?}").into_bytes())).collect();
        save_fonts(&dir, &old).unwrap();
        // The last face's temp path is a directory, so its write fails after the others succeeded.
        std::fs::create_dir(dir.join("RuneScape-Bold-12.ttf.tmp")).unwrap();
        let before = snapshot(&dir);
        let new: Vec<(Face, Vec<u8>)> = Face::ALL.iter().map(|&f| (f, b"new".to_vec())).collect();
        let (_, replaced_some) = save_fonts(&dir, &new).unwrap_err();
        assert!(!replaced_some);
        assert_eq!(snapshot(&dir), before, "every face as it was, no temp file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn to_rs_fonts_maps_each_face() {
        let rs = to_rs_fonts(vec![(Face::Bold12, vec![12]), (Face::Plain11, vec![11])]);
        assert_eq!(rs.bold12, Some(vec![12]));
        assert_eq!(rs.plain11, Some(vec![11]));
        assert!(rs.plain12.is_none());
        assert_eq!(rs.count(), 2);
    }

    /// Quill 8 was never drawn: it is no longer built, and an old build's file of it left
    /// on disk (never read) doesn't make the fonts count as outdated.
    #[test]
    fn quill8_is_no_longer_built() {
        assert_eq!(Face::ALL.len(), 3);
        let dir = scratch("quill8");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("RuneScape-Quill-8.ttf"), osrs_fonts::testutil::old_ttf()).unwrap();
        assert!(!outdated(&load(&dir)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
