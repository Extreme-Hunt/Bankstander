//! The app's own settings, kept in its private storage (never in the cache folder, which
//! may be cleared): the Display settings in `display.txt` ([`SettingsFile`]), and beside
//! them the "Continue" answers for unknown file versions (`versions::Accepted`).
//!
//! `display.txt` holds one `key=value` per line. Every build reads it the same tolerant
//! way, so builds of different ages can share one file: a key sets only itself, a bad
//! value leaves that key at its default, a missing key is its default, and a line this
//! build doesn't read (a later build's key) is kept and written back after the known
//! keys.
//!
//! A later build's new value of a key this build knows (`ui_scale=175`, a new `font=`) is
//! not kept: it reads as a bad value, so the key is at its default here, and the next
//! save writes that default over it. Keeping the raw line would clash with the known keys,
//! which are always written.
//!
//! Nothing here draws: the types are plain data, which the UI shows and edits.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// The Display settings' file, in [`dir_for`].
const FILE: &str = "display.txt";

/// Where the settings are kept, in the app's private storage, beside the drafts (see
/// `drafts::dir_for`): beside the app's own `…/cache` folder (desktop:
/// `%LOCALAPPDATA%\bankstander\settings`), or inside any other cache folder (the
/// desktop's fallback in the temp folder). On Android it is `<app data>/no_backup/settings`:
/// never cleared like the cache, and left out of Auto Backup and device transfer.
pub(crate) fn dir_for(cache_dir: &Path) -> PathBuf {
    dir_on(cache_dir, cfg!(target_os = "android"))
}

/// [`dir_for`] for `android` or not.
fn dir_on(cache_dir: &Path, android: bool) -> PathBuf {
    match (cache_dir.file_name().is_some_and(|n| n == "cache"), android) {
        (true, true) => cache_dir.with_file_name("no_backup").join("settings"),
        (true, false) => cache_dir.with_file_name("settings"),
        (false, _) => cache_dir.join("settings"),
    }
}

/// The text of settings file `name` in `dir`. Earlier versions kept it in `old_dir` (the
/// cache's `fonts` folder): while `dir` has none, that one is copied over once (the old
/// file is left, for older builds, and no longer used). `None`: in neither, or unreadable.
pub(crate) fn read_moved(dir: &Path, old_dir: &Path, name: &str) -> Option<String> {
    let path = dir.join(name);
    match std::fs::read(&path) {
        Ok(bytes) => return String::from_utf8(bytes).ok(),
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            log::warn!("reading {name} failed: {e}");
            return None;
        }
        Err(_) => {}
    }
    let bytes = std::fs::read(old_dir.join(name)).ok()?;
    match osrs_sync::write_atomic(&path, &bytes) {
        Ok(()) => log::info!("{name} moved to the settings folder"),
        Err(e) => log::warn!("moving {name} to the settings folder failed: {e}"),
    }
    String::from_utf8(bytes).ok()
}

/// The `old_dir` of [`read_moved`] for a test that reads its settings back: a folder that
/// can't exist (inside a file). `""` would read the folder the tests run in.
#[cfg(test)]
pub(crate) const NO_OLD_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml/no-old-settings");

/// "Interface size" steps, in percent (whole and quarter steps keep the pixel fonts crisp).
pub const UI_SCALES: [u16; 4] = [100, 125, 150, 200];

/// Settings > Display > "Font": the RuneScape faces (the default) or Noto Sans for every
/// text. Android's native text fields keep the system font either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontChoice {
    #[default]
    RuneScape,
    NotoSans,
}

/// The herb labels' length: RuneLite's short or medium name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelLength {
    Short,
    Medium,
}

/// "Hold before dragging (ms)" (Settings > Display): how long a touch on a draggable must
/// be held still before a move drags it rather than scrolling, 0 to [`DragHold::MAX_MS`]
/// milliseconds. At 0 a move past the touch slop drags at once (a swipe that starts off
/// the draggables still scrolls). A mouse never waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragHold(u16);

impl Default for DragHold {
    /// [`DragHold::DEFAULT_MS`].
    fn default() -> Self {
        DragHold(Self::DEFAULT_MS)
    }
}

impl DragHold {
    pub const MAX_MS: u16 = 1000;
    /// The default hold: how long a touch is held still before it may drag what it is on
    /// (see `widgets::drag_gesture`); a move before that scrolls.
    pub const DEFAULT_MS: u16 = 250;
    pub const OFF: DragHold = DragHold(0);

    /// `ms` if in range (0 to [`Self::MAX_MS`]).
    pub fn from_ms(ms: u16) -> Option<Self> {
        (ms <= Self::MAX_MS).then_some(DragHold(ms))
    }

    pub fn ms(self) -> u16 {
        self.0
    }

    pub fn secs(self) -> f64 {
        f64::from(self.0) / 1000.0
    }
}

/// Settings > Display: the herb labels on item slots, the holds before dragging, the
/// interface size and the font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DisplaySettings {
    pub seeds: bool,
    pub herbs: bool,
    pub grimy: bool,
    pub plants: bool,
    pub length: LabelLength,
    /// "Bank: hold before dragging" (bank items and tags), and "Swaps: …" (the swap
    /// chips). A file without them: the default.
    pub bank_drag_hold: DragHold,
    pub swaps_drag_hold: DragHold,
    /// "Interface size" in percent (one of [`UI_SCALES`]; one the screen has no room
    /// for is used as a smaller step, see `layout::fit_scale`), `None` until the user
    /// picks one (until then the default decided at start from the monitor, see
    /// `layout::auto_scale`).
    pub ui_scale: Option<u16>,
    /// "Font": the RuneScape faces (the default) or Noto Sans.
    pub font: FontChoice,
    /// The first start's offer to build the fonts and menus was answered (Build or Not
    /// now): it is never made again.
    pub build_offered: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings { seeds: true, herbs: true, grimy: true, plants: true, length: LabelLength::Short, bank_drag_hold: DragHold::default(), swaps_drag_hold: DragHold::default(), ui_scale: None, font: FontChoice::RuneScape, build_offered: false }
    }
}

/// `display.txt` as read: the settings, and the lines this build doesn't read, which a
/// save writes back as they were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SettingsFile {
    pub display: DisplaySettings,
    other: Vec<String>,
}

impl SettingsFile {
    /// The file in `dir` (see [`read_moved`] for `old_dir`); a missing or unreadable file
    /// is the defaults.
    pub(crate) fn load(dir: &Path, old_dir: &Path) -> SettingsFile {
        read_moved(dir, old_dir, FILE).map(|t| parse(&t)).unwrap_or_default()
    }

    /// Saves the file in `dir`, whole (see `osrs_sync::write_atomic`).
    pub(crate) fn save(&self, dir: &Path) -> io::Result<()> {
        osrs_sync::write_atomic(&dir.join(FILE), render(self).as_bytes())
    }

    /// This file with the settings `d` (its other lines kept).
    pub(crate) fn with(&self, d: DisplaySettings) -> SettingsFile {
        SettingsFile { display: d, other: self.other.clone() }
    }
}

fn render(f: &SettingsFile) -> String {
    let s = &f.display;
    let length = if s.length == LabelLength::Short { "short" } else { "medium" };
    let mut text = format!(
        "seeds={}\nherbs={}\ngrimy={}\nplants={}\nlength={length}\nbank_drag_hold={}\nswaps_drag_hold={}\n",
        s.seeds,
        s.herbs,
        s.grimy,
        s.plants,
        s.bank_drag_hold.ms(),
        s.swaps_drag_hold.ms()
    );
    if let Some(pct) = s.ui_scale {
        text.push_str(&format!("ui_scale={pct}\n"));
    }
    if s.font == FontChoice::NotoSans {
        text.push_str("font=noto_sans\n");
    }
    if s.build_offered {
        text.push_str("build_offered=true\n");
    }
    for l in &f.other {
        text.push_str(l);
        text.push('\n');
    }
    text
}

/// Reads `display.txt` key by key (see the module doc): never fails.
fn parse(text: &str) -> SettingsFile {
    let mut f = SettingsFile::default();
    let s = &mut f.display;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Some((k, v)) = line.split_once('=') else {
            f.other.push(line.to_string());
            continue;
        };
        let v = v.trim();
        let flag = |to: &mut bool| {
            if let Ok(b) = v.parse() {
                *to = b;
            }
        };
        match k.trim() {
            "seeds" => flag(&mut s.seeds),
            "herbs" => flag(&mut s.herbs),
            "grimy" => flag(&mut s.grimy),
            "plants" => flag(&mut s.plants),
            "length" => match v {
                "short" => s.length = LabelLength::Short,
                "medium" => s.length = LabelLength::Medium,
                _ => {}
            },
            key @ ("bank_drag_hold" | "swaps_drag_hold") => {
                // Milliseconds (past the range: the most there is); an earlier build
                // saved Off, Short or Long.
                let ms = match v {
                    "off" => Some(0),
                    "short" => Some(250),
                    "long" => Some(500),
                    n => n.parse::<u32>().ok().map(|n| n.min(u32::from(DragHold::MAX_MS)) as u16),
                };
                if let Some(h) = ms.and_then(DragHold::from_ms) {
                    *(if key == "bank_drag_hold" { &mut s.bank_drag_hold } else { &mut s.swaps_drag_hold }) = h;
                }
            }
            "font" => match v {
                "runescape" => s.font = FontChoice::RuneScape,
                "noto_sans" => s.font = FontChoice::NotoSans,
                _ => {}
            },
            "build_offered" => flag(&mut s.build_offered),
            "ui_scale" => s.ui_scale = v.parse::<u16>().ok().filter(|p| UI_SCALES.contains(p)),
            _ => f.other.push(line.to_string()),
        }
    }
    f
}

/// Writes the settings file on its own thread, so a change never waits for the disk on
/// the UI thread. Only the latest file asked for is written; dropping the writer
/// writes what is pending first.
pub(crate) struct Writer {
    shared: Arc<(Mutex<Pending>, Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Pending {
    next: Option<SettingsFile>,
    /// A file is being written.
    busy: bool,
    stop: bool,
}

impl Writer {
    /// A writer of the settings file in `dir`.
    pub(crate) fn spawn(dir: PathBuf) -> Writer {
        let shared = Arc::new((Mutex::new(Pending::default()), Condvar::new()));
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("settings-writer".into())
            .spawn(move || {
                let (lock, cv) = &*theirs;
                let mut p = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(f) = p.next.take() {
                        p.busy = true;
                        drop(p);
                        if let Err(e) = f.save(&dir) {
                            log::warn!("saving the display settings failed: {e}");
                        }
                        p = lock.lock().unwrap_or_else(|e| e.into_inner());
                        p.busy = false;
                        cv.notify_all();
                    } else if p.stop {
                        break;
                    } else {
                        p = cv.wait(p).unwrap_or_else(|e| e.into_inner());
                    }
                }
            })
            .ok();
        if thread.is_none() {
            log::warn!("the settings writer could not start: settings are not saved");
        }
        Writer { shared, thread }
    }

    /// Saves `f` soon, on the writer's thread (replacing any file not written yet).
    pub(crate) fn save(&self, f: SettingsFile) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap_or_else(|e| e.into_inner()).next = Some(f);
        cv.notify_all();
    }

    /// Waits until every file asked for is written.
    pub(crate) fn flush(&self) {
        if self.thread.is_none() {
            return;
        }
        let (lock, cv) = &*self.shared;
        let mut p = lock.lock().unwrap_or_else(|e| e.into_inner());
        while p.next.is_some() || p.busy {
            p = cv.wait(p).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        lock.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        cv.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's "no old folder" is one that can't exist, so a stray `display.txt` or
    /// `versions.txt` in the folder the tests run in is never read into a test.
    #[test]
    fn the_tests_old_dir_cannot_exist() {
        let old = Path::new(NO_OLD_DIR);
        assert!(old.is_absolute(), "{old:?} is relative to where the tests run");
        assert!(!old.join(FILE).exists() && !old.join("versions.txt").exists());
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join("bankstander-settings").join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn file_text(dir: &Path) -> String {
        std::fs::read_to_string(dir.join(FILE)).unwrap()
    }

    /// The settings folder is in the app's private storage, beside the drafts: on Android
    /// in `no_backup` (never cleared with the cache), on the desktop beside `cache`.
    #[test]
    fn settings_live_beside_drafts_not_in_the_cache() {
        assert_eq!(dir_on(Path::new("/data/user/0/app/cache"), true), Path::new("/data/user/0/app/no_backup/settings"));
        assert_eq!(dir_on(Path::new("C:/x/bankstander/cache"), false), Path::new("C:/x/bankstander/settings"));
        assert_eq!(dir_on(Path::new("/tmp/t"), false), Path::new("/tmp/t/settings"));
        assert_eq!(dir_on(Path::new("/tmp/t"), true), Path::new("/tmp/t/settings"));
    }

    /// An upgrade finds `display.txt` and `versions.txt` in `<cache>/fonts`: both are
    /// copied to the settings folder once, the old files left; a cleared cache then keeps
    /// them.
    #[test]
    fn settings_move_out_of_the_cache_folder_once() {
        let root = scratch("move");
        let (cache, settings) = (root.join("cache"), root.join("settings"));
        let old = crate::fonts::fonts_dir(&cache);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(FILE), "font=noto_sans\nui_scale=150\n").unwrap();
        std::fs::write(old.join("versions.txt"), "entryswaps=2\n").unwrap();
        let check = || {
            let f = SettingsFile::load(&settings, &old);
            assert_eq!((f.display.font, f.display.ui_scale), (FontChoice::NotoSans, Some(150)));
            let accepted = crate::versions::Accepted::load(&settings, &old);
            assert!(accepted.versions().contains(osrs_sync::Format::Swaps, "2"));
        };
        check();
        assert!(settings.join(FILE).is_file() && settings.join("versions.txt").is_file(), "copied");
        assert!(old.join(FILE).is_file() && old.join("versions.txt").is_file(), "the old files are left");
        std::fs::remove_dir_all(&cache).unwrap();
        check();
        // Once the new file is there, it wins over the old one.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(FILE), "font=runescape\n").unwrap();
        assert_eq!(SettingsFile::load(&settings, &old).display.font, FontChoice::NotoSans);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A newer build's file: an unknown key, a scale step this build lacks, a known key
    /// after them. Every other key is read, and the unknown line is written back.
    #[test]
    fn display_settings_keep_unknown_lines_and_other_keys() {
        let dir = scratch("unknown");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "font=noto_sans\nui_scale=175\ntheme=dark\nbank_drag_hold=600\n").unwrap();
        let f = SettingsFile::load(&dir, &dir.join("old"));
        assert_eq!(f.display.font, FontChoice::NotoSans);
        assert_eq!(f.display.ui_scale, None);
        assert_eq!(f.display.bank_drag_hold.ms(), 600);
        f.with(DisplaySettings { seeds: false, ..f.display }).save(&dir).unwrap();
        let text = file_text(&dir);
        assert!(text.contains("\ntheme=dark\n") && text.contains("seeds=false\n"), "{text}");
        let again = SettingsFile::load(&dir, &dir.join("old"));
        assert!(!again.display.seeds);
        again.save(&dir).unwrap();
        assert_eq!(file_text(&dir).matches("theme=dark").count(), 1, "written back once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_value_resets_only_its_key() {
        let s = parse("seeds=maybe\nherbs=false\n").display;
        assert!(s.seeds, "the default");
        assert!(!s.herbs);
        let s = parse("font=comic\nlength=medium\nbank_drag_hold=lots\nswaps_drag_hold=0\n").display;
        assert_eq!((s.font, s.length, s.bank_drag_hold, s.swaps_drag_hold), (FontChoice::RuneScape, LabelLength::Medium, DragHold::default(), DragHold::OFF));
    }

    /// Saves leave the UI thread; the last one asked for is what ends up on disk.
    #[test]
    fn settings_writes_leave_the_ui_thread_and_last_wins() {
        let dir = scratch("writer");
        let w = Writer::spawn(dir.clone());
        let file = |pct| SettingsFile::default().with(DisplaySettings { ui_scale: Some(pct), ..DisplaySettings::default() });
        let (a, b, c) = (file(100), file(125), file(150));
        w.save(a);
        w.save(b);
        w.save(c.clone());
        w.flush();
        assert_eq!(file_text(&dir), render(&c));
        // Dropped: what is pending is written first.
        let d = file(200);
        w.save(d.clone());
        drop(w);
        assert_eq!(file_text(&dir), render(&d));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_roundtrip_and_corrupt_is_default() {
        let dir = scratch("roundtrip");
        let load = |d: &Path| SettingsFile::load(d, &d.join("old")).display;
        let save = |d: &Path, s: &DisplaySettings| SettingsFile::default().with(*s).save(d);
        assert_eq!(load(&dir), DisplaySettings::default(), "missing");
        let holds = [0, 1, 250, 999, 1000].map(|ms| DragHold::from_ms(ms).unwrap());
        for (bank_drag_hold, swaps_drag_hold) in holds.iter().flat_map(|&b| holds.iter().map(move |&w| (b, w))) {
            let s = DisplaySettings { seeds: false, herbs: true, grimy: false, plants: false, length: LabelLength::Medium, bank_drag_hold, swaps_drag_hold, ui_scale: None, font: FontChoice::RuneScape, build_offered: bank_drag_hold.ms() == 0 };
            save(&dir, &s).unwrap();
            assert_eq!(load(&dir), s, "each kept on its own");
        }
        // A file from before the hold settings: its own values, and both Short.
        std::fs::write(dir.join(FILE), "seeds=false\nherbs=true\ngrimy=true\nplants=true\nlength=medium\n").unwrap();
        let old = load(&dir);
        assert_eq!((old.seeds, old.length, old.bank_drag_hold.ms(), old.swaps_drag_hold.ms()), (false, LabelLength::Medium, 250, 250));
        // Saved in milliseconds.
        save(&dir, &DisplaySettings { bank_drag_hold: DragHold::OFF, ..DisplaySettings::default() }).unwrap();
        let text = file_text(&dir);
        assert!(text.contains("bank_drag_hold=0\n") && text.contains("swaps_drag_hold=250\n"), "{text}");
        // The words the previous build saved: Off, Short and Long.
        for (word, ms) in [("off", 0), ("short", 250), ("long", 500)] {
            std::fs::write(dir.join(FILE), format!("seeds=true\nherbs=true\ngrimy=true\nplants=true\nlength=short\nbank_drag_hold={word}\nswaps_drag_hold={word}\n")).unwrap();
            let s = load(&dir);
            assert_eq!((s.bank_drag_hold.ms(), s.swaps_drag_hold.ms()), (ms, ms), "{word}");
        }
        // Past the range (edited by hand): the most there is.
        std::fs::write(dir.join(FILE), "seeds=true\nherbs=true\ngrimy=true\nplants=true\nlength=short\nbank_drag_hold=5000\n").unwrap();
        assert_eq!(load(&dir).bank_drag_hold.ms(), 1000);
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [FILE], "no temporary file is left");
        // A bad value: that key's default, the others kept.
        std::fs::write(dir.join(FILE), "seeds=maybe\ngrimy=false\n").unwrap();
        assert_eq!(load(&dir), DisplaySettings { grimy: false, ..DisplaySettings::default() }, "corrupt");
        std::fs::write(dir.join(FILE), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(load(&dir), DisplaySettings::default(), "binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Interface size": saved only once picked, one of the four steps; another number
    /// (edited by hand, or a later build's step) is that key's default, the others kept.
    #[test]
    fn ui_scale_is_saved_once_picked() {
        assert!(!render(&SettingsFile::default()).contains("ui_scale"), "never picked");
        for pct in UI_SCALES {
            let f = SettingsFile::default().with(DisplaySettings { ui_scale: Some(pct), ..DisplaySettings::default() });
            assert_eq!(parse(&render(&f)).display, f.display);
        }
        let text = render(&SettingsFile::default()).replace("length=short\n", "length=medium\nui_scale=137\n");
        let s = parse(&text).display;
        assert_eq!((s.ui_scale, s.length), (None, LabelLength::Medium));
    }

    /// "Font": RuneScape unless Noto Sans was picked (an older file has none).
    #[test]
    fn font_choice_is_saved() {
        let f = SettingsFile::default().with(DisplaySettings { font: FontChoice::NotoSans, ..DisplaySettings::default() });
        assert!(render(&f).contains("font=noto_sans\n"));
        assert_eq!(parse(&render(&f)).display, f.display);
        assert_eq!(parse("font=runescape\n").display.font, FontChoice::RuneScape);
        assert_eq!(parse("font=comic\n").display.font, FontChoice::RuneScape);
    }

    #[test]
    fn old_display_file_keeps_choices() {
        let s = parse("seeds=false\nherbs=true\ngrimy=false\nlength=medium\n").display;
        assert!(!s.seeds && s.herbs && !s.grimy && s.plants);
        assert_eq!(s.length, LabelLength::Medium);
        let f = SettingsFile::default().with(DisplaySettings { plants: false, ..s });
        assert!(!parse(&render(&f)).display.plants);
    }
}
