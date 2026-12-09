//! Item icons from RuneLite, loaded on background threads and cached on disk as
//! `<cache>/item-icons/<id>.png`.
//!
//! The icons asked for in the newest frame load first, and a queued icon no frame has
//! asked for lately (a row scrolled away, a search typed past) is dropped unloaded.
//! "RuneLite has no icon" is remembered on disk (`<id>.none`) and asked again after
//! [`NO_ICON_RECHECK`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use osrs_items::{IconError, ItemDb};

const WORKERS: usize = 4;
/// A failed icon is asked for again after this long (it may have been offline).
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// A queued icon that no frame has asked for in this many frames is dropped unloaded.
const STALE_FRAMES: u64 = 2;
/// How long "RuneLite has no icon" is believed before RuneLite is asked again.
pub const NO_ICON_RECHECK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A "no icon" mark dated further ahead than this (the clock was turned back) is not
/// believed; a little ahead is clock skew.
const FUTURE_SKEW: Duration = Duration::from_secs(24 * 60 * 60);
/// The largest icon accepted, per side: RuneLite's are 36×32. A bigger picture is no icon,
/// and is refused from its header, before its pixels are decoded.
const MAX_ICON_SIDE: u32 = 64;

/// Gets an item's PNG by id (RuneLite; tests use their own).
pub(crate) type Fetch = fn(i32) -> Result<Vec<u8>, IconError>;

/// The fetch of tests, which never go to the network: an icon not cached fails as if
/// offline.
#[cfg(test)]
pub(crate) fn offline(_: i32) -> Result<Vec<u8>, IconError> {
    Err(IconError::Failed("no network in tests".into()))
}

/// An icon waiting for a worker.
struct Waiting {
    /// Decode it for a texture; else only make sure the file is cached.
    decode: bool,
    /// The last frame that asked for it.
    wanted: u64,
    /// Order of asking, among those wanted in the same frame.
    seq: u64,
    ctx: egui::Context,
}

/// The icons waiting for a worker, shared with the workers.
#[derive(Default)]
struct Queue {
    waiting: HashMap<i32, Waiting>,
    /// The newest frame the UI asked in.
    now: u64,
    seq: u64,
    /// The [`Icons`] is gone: the workers stop.
    closed: bool,
}

impl Queue {
    /// The icon to load next: of those wanted in the newest frame, the first asked.
    /// Icons no frame has wanted in [`STALE_FRAMES`] are taken out into `dropped`.
    fn take(&mut self, dropped: &mut Vec<i32>) -> Option<(i32, Waiting)> {
        let now = self.now;
        self.waiting.retain(|&id, w| {
            let fresh = now.saturating_sub(w.wanted) <= STALE_FRAMES;
            if !fresh {
                dropped.push(id);
            }
            fresh
        });
        let id = self.waiting.iter().max_by_key(|(_, w)| (w.wanted, std::cmp::Reverse(w.seq))).map(|(&id, _)| id)?;
        self.waiting.remove_entry(&id)
    }
}

struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

/// What became of an icon a worker took.
enum Loaded {
    Image(egui::ColorImage),
    /// A file-only job: the file is cached.
    Cached,
    /// Dropped unloaded: no frame wanted it any more.
    Dropped,
    Failed(IconError),
}

pub struct Icons {
    shared: Arc<Shared>,
    done: Receiver<(i32, Loaded)>,
    /// The frame the icons were last asked in.
    frame: u64,
    textures: HashMap<i32, egui::TextureHandle>,
    /// Queued or loading.
    pending: HashSet<i32>,
    /// When each icon last failed to load.
    failed: HashMap<i32, Instant>,
    /// Ids RuneLite has no icon for (404): never asked again this run.
    missing: HashSet<i32>,
    /// Where the icons are cached (`<dir>/item-icons/<id>.png`).
    dir: PathBuf,
    /// Ids whose cached file is known to be there.
    files: HashSet<i32>,
}

impl Drop for Icons {
    fn drop(&mut self) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.closed = true;
        }
        self.shared.ready.notify_all();
    }
}

impl Icons {
    /// Starts the worker threads; icons are cached under `cache_dir/item-icons` and an
    /// icon not cached is got with `fetch` (the app: `osrs_items::fetch_icon`).
    pub fn new(cache_dir: &Path, fetch: Fetch) -> Icons {
        Icons::with_fetch(cache_dir, fetch, WORKERS)
    }

    fn with_fetch(cache_dir: &Path, fetch: Fetch, workers: usize) -> Icons {
        // The wiki pictures earlier builds cached; never read again. Best effort.
        let old = cache_dir.join("icons");
        std::thread::spawn(move || {
            if old.is_dir() {
                if let Err(e) = std::fs::remove_dir_all(&old) {
                    log::info!("removing the old icon cache {}: {e}", old.display());
                }
            }
        });
        let shared = Arc::new(Shared { queue: Mutex::new(Queue::default()), ready: Condvar::new() });
        let (done_tx, done) = channel::<(i32, Loaded)>();
        for _ in 0..workers {
            let shared = Arc::clone(&shared);
            let done_tx = done_tx.clone();
            let cache_dir = cache_dir.to_path_buf();
            std::thread::spawn(move || loop {
                let mut dropped = Vec::new();
                let next = {
                    let Ok(mut q) = shared.queue.lock() else { return };
                    loop {
                        if q.closed {
                            return;
                        }
                        if let Some(job) = q.take(&mut dropped) {
                            break Some(job);
                        }
                        if !dropped.is_empty() {
                            break None;
                        }
                        q = match shared.ready.wait(q) {
                            Ok(q) => q,
                            Err(_) => return,
                        };
                    }
                };
                for id in dropped {
                    if done_tx.send((id, Loaded::Dropped)).is_err() {
                        return;
                    }
                }
                let Some((id, job)) = next else { continue };
                // A panic (a bad PNG in the decoder, say) fails this icon only: the
                // worker lives on, and the id is never left loading.
                let load = || match load_or_fetch(&cache_dir, id, fetch, SystemTime::now()) {
                    Ok(img) if job.decode => Loaded::Image(img),
                    Ok(_) if cache_path(&cache_dir, id).is_file() => Loaded::Cached,
                    Ok(_) => Loaded::Failed(IconError::Failed("not cached".into())),
                    Err(e) => Loaded::Failed(e),
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load)).unwrap_or_else(|p| {
                    Loaded::Failed(IconError::Failed(format!("stopped with an error: {}", crate::app::panic_message(p.as_ref()))))
                });
                if done_tx.send((id, result)).is_err() {
                    return;
                }
                job.ctx.request_repaint();
            });
        }
        Icons {
            shared,
            done,
            frame: 0,
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
            missing: HashSet::new(),
            dir: cache_dir.to_path_buf(),
            files: HashSet::new(),
        }
    }

    /// The cached file of `id`'s icon (for the native add dialog), if it is on disk;
    /// otherwise it is fetched (no texture is made) and `None` is returned meanwhile,
    /// and also when RuneLite has none, it failed or `db` doesn't know the item, as for
    /// [`Icons::texture`]. Never blocks but for a look at the disk.
    pub fn file(&mut self, ctx: &egui::Context, db: &ItemDb, id: i32) -> Option<PathBuf> {
        self.collect(ctx);
        let path = cache_path(&self.dir, id);
        if self.files.contains(&id) {
            return Some(path);
        }
        if self.pending.contains(&id) {
            self.want(id, false);
            return None;
        }
        if !self.may_ask(id) {
            return None;
        }
        if path.is_file() {
            self.files.insert(id);
            return Some(path);
        }
        self.ask(ctx, db, id, false);
        None
    }

    /// The icon for `id`, or `None` while it loads, if RuneLite has none, if it failed
    /// (it is tried again after [`RETRY_AFTER`]), or if `db` doesn't know the item.
    /// Never blocks.
    pub fn texture(&mut self, ctx: &egui::Context, db: &ItemDb, id: i32) -> Option<egui::TextureHandle> {
        self.collect(ctx);
        if let Some(t) = self.textures.get(&id) {
            return Some(t.clone());
        }
        if self.pending.contains(&id) {
            self.want(id, true);
        } else if self.may_ask(id) {
            self.ask(ctx, db, id, true);
        }
        None
    }

    /// Whether `id` may be asked for now: not missing at RuneLite, and not failed
    /// within [`RETRY_AFTER`].
    fn may_ask(&mut self, id: i32) -> bool {
        if self.missing.contains(&id) {
            return false;
        }
        if let Some(at) = self.failed.get(&id) {
            if at.elapsed() < RETRY_AFTER {
                return false;
            }
            self.failed.remove(&id);
        }
        true
    }

    /// Queues `id` (an item `db` knows), decoded for a texture or only cached.
    fn ask(&mut self, ctx: &egui::Context, db: &ItemDb, id: i32, decode: bool) {
        if db.get(id).is_none() {
            return;
        }
        let Ok(mut q) = self.shared.queue.lock() else { return };
        q.seq += 1;
        let seq = q.seq;
        q.waiting.insert(id, Waiting { decode, wanted: self.frame, seq, ctx: ctx.clone() });
        drop(q);
        self.shared.ready.notify_one();
        self.pending.insert(id);
    }

    /// This frame still wants `id`, which is queued or loading.
    fn want(&self, id: i32, decode: bool) {
        if let Ok(mut q) = self.shared.queue.lock() {
            if let Some(w) = q.waiting.get_mut(&id) {
                w.wanted = self.frame;
                w.decode |= decode;
            }
        }
    }

    /// Puts a ready icon in the cache, so a test needs no network.
    #[cfg(test)]
    pub fn insert_for_test(&mut self, ctx: &egui::Context, id: i32) {
        let img = egui::ColorImage::filled([32, 32], egui::Color32::from_rgb(200, 60, 60));
        self.textures.insert(id, ctx.load_texture(format!("item-{id}"), img, egui::TextureOptions::NEAREST));
    }

    /// Are icons still loading?
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn collect(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if frame != self.frame {
            self.frame = frame;
            if let Ok(mut q) = self.shared.queue.lock() {
                q.now = frame;
            }
        }
        while let Ok((id, result)) = self.done.try_recv() {
            self.pending.remove(&id);
            match result {
                Loaded::Image(img) => {
                    let tex = ctx.load_texture(format!("item-{id}"), img, egui::TextureOptions::NEAREST);
                    self.textures.insert(id, tex);
                }
                Loaded::Cached => {
                    self.files.insert(id);
                }
                Loaded::Dropped => {}
                Loaded::Failed(IconError::NotFound) => {
                    log::info!("icon {id}: RuneLite has none");
                    self.missing.insert(id);
                }
                Loaded::Failed(IconError::Failed(e)) => {
                    log::warn!("icon {id}: {e}");
                    self.failed.insert(id, Instant::now());
                }
            }
        }
    }
}

/// Item `id`'s icon, decoded: from the cache, or fetched with `fetch` and cached.
///
/// - Only bytes that decode as a PNG are cached; a cached file that doesn't decode is
///   deleted and fetched again.
/// - "RuneLite has none" is remembered by an empty `<id>.none` file; until it is
///   [`NO_ICON_RECHECK`] old (by `now`), the answer is given without asking.
/// - A failed cache write is not an error: the icon is still returned.
pub fn load_or_fetch(
    cache_dir: &Path,
    id: i32,
    fetch: impl Fn(i32) -> Result<Vec<u8>, IconError>,
    now: SystemTime,
) -> Result<egui::ColorImage, IconError> {
    let path = cache_path(cache_dir, id);
    if let Ok(bytes) = std::fs::read(&path) {
        match decode(&bytes) {
            Ok(img) => return Ok(img),
            Err(e) => {
                log::warn!("cached icon {id} is no PNG ({e}); fetching it again");
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    let none = none_path(cache_dir, id);
    let checked = std::fs::metadata(&none).and_then(|m| m.modified());
    let fresh = |at: SystemTime| match now.duration_since(at) {
        Ok(age) => age < NO_ICON_RECHECK,
        // From the future: a little is clock skew; more, and the clock was turned back.
        Err(ahead) => ahead.duration() <= FUTURE_SKEW,
    };
    if checked.is_ok_and(fresh) {
        return Err(IconError::NotFound);
    }
    let bytes = match fetch(id) {
        Err(IconError::NotFound) => {
            if let Err(e) = write_atomic(&none, b"") {
                log::warn!("remembering icon {id} has none: {e}");
            }
            return Err(IconError::NotFound);
        }
        r => r?,
    };
    let img = decode(&bytes).map_err(|e| IconError::Failed(format!("RuneLite sent no PNG: {e}")))?;
    if let Err(e) = write_atomic(&path, &bytes) {
        log::warn!("caching icon {id}: {e}");
    }
    let _ = std::fs::remove_file(&none);
    Ok(img)
}

/// Where item `id`'s icon is cached: `<cache>/item-icons/<id>.png`.
pub fn cache_path(cache_dir: &Path, id: i32) -> PathBuf {
    cache_dir.join("item-icons").join(format!("{id}.png"))
}

/// The mark that RuneLite has no icon for `id`: `<cache>/item-icons/<id>.none`.
fn none_path(cache_dir: &Path, id: i32) -> PathBuf {
    cache_dir.join("item-icons").join(format!("{id}.none"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Unique per write, so concurrent workers never share a temp file.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{n}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The PNG `png` as an image. One bigger than [`MAX_ICON_SIDE`] a side is refused from its
/// header, before its pixels are decoded.
pub(crate) fn decode(png: &[u8]) -> Result<egui::ColorImage, String> {
    let reader = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let decoder = reader.into_decoder().map_err(|e| format!("bad png: {e}"))?;
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    if w > MAX_ICON_SIDE || h > MAX_ICON_SIDE {
        return Err(format!("{w}×{h} is too big for an icon (at most {MAX_ICON_SIDE}×{MAX_ICON_SIDE})"));
    }
    let img = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("bad png: {e}"))?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::AtomicUsize;

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bankstander-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn db_of(id: i32) -> ItemDb {
        ItemDb::from_items(vec![osrs_items::Item { id, name: format!("Item {id}"), variant: false }])
    }

    /// Collects results until no icon is loading (or 10 s passed).
    fn settle(icons: &mut Icons, ctx: &egui::Context) {
        for _ in 0..200 {
            icons.collect(ctx);
            if !icons.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("icons still loading");
    }

    #[test]
    fn icon_cache_path_is_item_icons_id() {
        let dir = Path::new("/cache");
        assert_eq!(cache_path(dir, 995), dir.join("item-icons").join("995.png"));
        assert_eq!(cache_path(dir, -1).parent().unwrap(), dir.join("item-icons"));
    }

    fn png_of(w: u32, h: u32) -> Vec<u8> {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    fn now() -> SystemTime {
        SystemTime::now()
    }

    #[test]
    fn fetches_once_then_uses_cache() {
        let dir = tmp_dir("icons");
        let calls = Cell::new(0);
        let fetch = |id: i32| {
            calls.set(calls.get() + 1);
            assert_eq!(id, 5341);
            Ok(png_of(3, 2))
        };
        assert_eq!(load_or_fetch(&dir, 5341, fetch, now()).unwrap().size, [3, 2]);
        assert_eq!(std::fs::read(dir.join("item-icons").join("5341.png")).unwrap(), png_of(3, 2));
        assert_eq!(load_or_fetch(&dir, 5341, fetch, now()).unwrap().size, [3, 2]);
        assert_eq!(calls.get(), 1);
        // No temp files left behind.
        assert_eq!(std::fs::read_dir(dir.join("item-icons")).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fetch_error_is_not_cached() {
        let dir = tmp_dir("icons-err");
        let r = load_or_fetch(&dir, 1, |_| Err(IconError::Failed("offline".into())), now());
        assert_eq!(r.unwrap_err(), IconError::Failed("offline".into()));
        assert!(!cache_path(&dir, 1).exists());
        let r = load_or_fetch(&dir, 1004, |_| Err(IconError::NotFound), now());
        assert_eq!(r.unwrap_err(), IconError::NotFound);
        assert!(!cache_path(&dir, 1004).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A 200 that isn't a PNG (an error page, a cut-off body) is never cached, so the
    /// next try asks again; a bad file already in the cache is replaced.
    #[test]
    fn only_a_png_is_cached() {
        let dir = tmp_dir("icons-png");
        let calls = Cell::new(0);
        let html = |_| {
            calls.set(calls.get() + 1);
            Ok(b"<html>Just a moment...</html>".to_vec())
        };
        let r = load_or_fetch(&dir, 4151, html, now());
        assert!(matches!(&r, Err(IconError::Failed(e)) if e.contains("no PNG")), "{r:?}");
        assert!(!cache_path(&dir, 4151).exists(), "not cached");
        let cut = png_of(36, 32)[..20].to_vec();
        assert!(load_or_fetch(&dir, 4151, |_| Ok(cut.clone()), now()).is_err());
        assert!(!cache_path(&dir, 4151).exists(), "a cut-off PNG neither");
        // A bad file cached by an older build: deleted and fetched again.
        write_atomic(&cache_path(&dir, 4151), b"<html>").unwrap();
        let img = load_or_fetch(&dir, 4151, |_| Ok(png_of(36, 32)), now()).unwrap();
        assert_eq!(img.size, [36, 32]);
        assert_eq!(std::fs::read(cache_path(&dir, 4151)).unwrap(), png_of(36, 32));
        assert_eq!(calls.get(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "No icon" is kept on disk, so a new run doesn't ask again, until it is a week old.
    #[test]
    fn no_icon_is_remembered_for_a_week() {
        let dir = tmp_dir("icons-none");
        let calls = Cell::new(0);
        let none = |_| {
            calls.set(calls.get() + 1);
            Err(IconError::NotFound)
        };
        assert_eq!(load_or_fetch(&dir, 1004, none, now()), Err(IconError::NotFound));
        assert!(none_path(&dir, 1004).is_file(), "remembered");
        let day = Duration::from_secs(24 * 60 * 60);
        assert_eq!(load_or_fetch(&dir, 1004, none, now() + 6 * day), Err(IconError::NotFound));
        assert_eq!(calls.get(), 1, "not asked again within the week");
        // A week on, RuneLite is asked again; now it has one.
        let img = load_or_fetch(&dir, 1004, |_| Ok(png_of(2, 2)), now() + 8 * day).unwrap();
        assert_eq!(img.size, [2, 2]);
        assert!(!none_path(&dir, 1004).exists(), "the mark goes once there is an icon");
        // An old mark (by its time on disk) is asked again too.
        assert!(load_or_fetch(&dir, 1005, none, now()).is_err());
        let old = SystemTime::now() - 8 * day;
        std::fs::File::options().write(true).open(none_path(&dir, 1005)).unwrap().set_modified(old).unwrap();
        assert!(load_or_fetch(&dir, 1005, none, now()).is_err());
        assert_eq!(calls.get(), 3, "asked again, and remembered afresh");
        let fresh = std::fs::metadata(none_path(&dir, 1005)).unwrap().modified().unwrap();
        assert!(fresh > old + day, "the mark's time is renewed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A mark dated a little ahead (clock skew) is believed; one more than a day ahead
    /// (the clock was turned back) is not, so RuneLite is asked again.
    #[test]
    fn a_no_icon_mark_far_in_the_future_is_stale() {
        let dir = tmp_dir("icons-none-future");
        let calls = Cell::new(0);
        let none = |_| {
            calls.set(calls.get() + 1);
            Err(IconError::NotFound)
        };
        assert!(load_or_fetch(&dir, 1006, none, now()).is_err());
        let hour = Duration::from_secs(60 * 60);
        let mark = std::fs::File::options().write(true).open(none_path(&dir, 1006)).unwrap();
        mark.set_modified(SystemTime::now() + 2 * hour).unwrap();
        assert!(load_or_fetch(&dir, 1006, none, now()).is_err());
        assert_eq!(calls.get(), 1, "two hours ahead: believed");
        mark.set_modified(SystemTime::now() + 30 * hour).unwrap();
        drop(mark);
        assert!(load_or_fetch(&dir, 1006, none, now()).is_err());
        assert_eq!(calls.get(), 2, "a day and more ahead: asked again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With the one worker busy, icons asked in a newer frame load first, and in one
    /// frame the first asked first; an icon no frame asked for lately is dropped.
    #[test]
    fn newest_frame_first_and_stale_icons_dropped() {
        static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static ORDER: Mutex<Vec<i32>> = Mutex::new(Vec::new());
        fn gated(id: i32) -> Result<Vec<u8>, IconError> {
            while !OPEN.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            ORDER.lock().unwrap().push(id);
            let mut png = Vec::new();
            image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            Ok(png)
        }
        let dir = tmp_dir("icons-order");
        let mut icons = Icons::with_fetch(&dir, gated, 1);
        let ctx = egui::Context::default();
        let ids = [1, 2, 3, 4, 5, 6];
        let db = ItemDb::from_items(ids.iter().map(|&id| osrs_items::Item { id, name: format!("Item {id}"), variant: false }).collect());
        let next_frame = || {
            let _ = ctx.run_ui(Default::default(), |_| {});
        };
        let ask = |icons: &mut Icons, id| assert!(icons.texture(&ctx, &db, id).is_none());
        ask(&mut icons, 1); // the worker takes it and waits at the gate
        while icons.shared.queue.lock().unwrap().waiting.contains_key(&1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        // An older frame: 2 and 3 (typed past). The newest: 4, 5 and 6, then 2 again.
        ask(&mut icons, 2);
        ask(&mut icons, 3);
        for _ in 0..=STALE_FRAMES {
            next_frame();
        }
        for id in [4, 5, 6, 2] {
            ask(&mut icons, id);
        }
        OPEN.store(true, Ordering::SeqCst);
        settle(&mut icons, &ctx);
        assert_eq!(*ORDER.lock().unwrap(), [1, 2, 4, 5, 6], "3 was dropped, the rest in order");
        assert!(icons.texture(&ctx, &db, 6).is_some());
        assert!(!icons.failed.contains_key(&3) && !icons.missing.contains(&3), "dropped is not failed");
        // Asked for again, it loads.
        ask(&mut icons, 3);
        settle(&mut icons, &ctx);
        assert!(icons.texture(&ctx, &db, 3).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn not_found_icon_not_retried() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn none(_: i32) -> Result<Vec<u8>, IconError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err(IconError::NotFound)
        }
        let dir = tmp_dir("icons-404");
        let mut icons = Icons::with_fetch(&dir, none, WORKERS);
        let ctx = egui::Context::default();
        let db = db_of(1004);
        assert!(icons.texture(&ctx, &db, 1004).is_none());
        settle(&mut icons, &ctx);
        assert!(icons.missing.contains(&1004) && !icons.failed.contains_key(&1004));
        // Not asked again, not even after the retry wait of a failed icon.
        assert!(icons.texture(&ctx, &db, 1004).is_none());
        assert!(!icons.busy(), "not asked again");
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A panic while loading marks that icon failed (to be retried later), and the
    /// workers keep loading others.
    #[test]
    fn panicking_load_fails_that_icon_only() {
        fn bad(id: i32) -> Result<Vec<u8>, IconError> {
            if id < 100 {
                panic!("bad icon {id}");
            }
            let mut png = Vec::new();
            image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            Ok(png)
        }
        let dir = tmp_dir("icons-panic");
        let mut icons = Icons::with_fetch(&dir, bad, WORKERS);
        let ctx = egui::Context::default();
        // More panics than workers.
        let ids: Vec<i32> = (1..=WORKERS as i32 + 2).collect();
        let db = ItemDb::from_items(ids.iter().chain(&[995]).map(|&id| osrs_items::Item { id, name: format!("Item {id}"), variant: false }).collect());
        for &id in &ids {
            assert!(icons.texture(&ctx, &db, id).is_none());
        }
        settle(&mut icons, &ctx);
        assert!(ids.iter().all(|id| icons.failed.contains_key(id)), "each marked failed");
        assert!(icons.texture(&ctx, &db, 995).is_none());
        settle(&mut icons, &ctx);
        assert!(icons.texture(&ctx, &db, 995).is_some(), "the workers still load icons");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_icon_is_retried_after_a_while() {
        let dir = tmp_dir("icons-retry");
        let mut icons = Icons::new(&dir, crate::icons::offline);
        let ctx = egui::Context::default();
        let db = db_of(5295);
        icons.failed.insert(5295, Instant::now());
        assert!(icons.texture(&ctx, &db, 5295).is_none());
        assert!(!icons.pending.contains(&5295), "not asked again yet");
        // Cached on disk, so the retry never goes to the network.
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        write_atomic(&cache_path(&dir, 5295), &png).unwrap();
        icons.failed.insert(5295, Instant::now() - RETRY_AFTER);
        assert!(icons.texture(&ctx, &db, 5295).is_none());
        assert!(icons.pending.contains(&5295) && !icons.failed.contains_key(&5295), "asked again");
        settle(&mut icons, &ctx);
        assert!(icons.texture(&ctx, &db, 5295).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn icon_file_once_loaded() {
        fn png(_: i32) -> Result<Vec<u8>, IconError> {
            let mut png = Vec::new();
            image::RgbaImage::from_pixel(36, 32, image::Rgba([1, 2, 3, 255]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            Ok(png)
        }
        let dir = tmp_dir("icons-file");
        let mut icons = Icons::with_fetch(&dir, png, WORKERS);
        let ctx = egui::Context::default();
        let db = db_of(5295);
        assert_eq!(icons.file(&ctx, &db, 5295), None, "loading");
        assert!(icons.busy(), "asked for");
        settle(&mut icons, &ctx);
        let path = icons.file(&ctx, &db, 5295).expect("loaded");
        assert_eq!(path, cache_path(&dir, 5295));
        assert!(path.is_file());
        assert!(icons.textures.is_empty(), "no texture just for the path");
        assert_eq!(icons.file(&ctx, &db, 1), None, "an item the list doesn't know");
        // A file already cached is given at once, without asking for it.
        let db = db_of(4151);
        write_atomic(&cache_path(&dir, 4151), &png(4151).unwrap()).unwrap();
        assert_eq!(icons.file(&ctx, &db, 4151), Some(cache_path(&dir, 4151)));
        assert!(!icons.busy(), "not fetched");
        // A texture loaded earlier is no proof of a file (the cache write may have failed).
        icons.insert_for_test(&ctx, 952);
        assert_eq!(icons.file(&ctx, &db_of(952), 952), None);
        settle(&mut icons, &ctx);
        assert_eq!(icons.file(&ctx, &db_of(952), 952), Some(cache_path(&dir, 952)), "fetched and cached");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_wiki_icon_cache_is_removed() {
        let dir = tmp_dir("icons-old");
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(dir.join("icons").join("Ranarr_seed_5.png"), b"x").unwrap();
        let _icons = Icons::new(&dir, crate::icons::offline);
        for _ in 0..200 {
            if !dir.join("icons").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!dir.join("icons").exists(), "the old wiki pictures are gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_png() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let img = decode(&png).unwrap();
        assert_eq!(img.size, [3, 2]);
        assert!(decode(b"nope").is_err());
    }

    /// Icons are 36×32: a PNG over 64 a side is refused, and never cached.
    #[test]
    fn an_oversized_png_is_no_icon() {
        assert_eq!(decode(&png_of(64, 64)).unwrap().size, [64, 64]);
        for (w, h) in [(65, 1), (1, 65), (4000, 4000)] {
            let e = decode(&png_of(w, h)).unwrap_err();
            assert!(e.contains("too big"), "{w}×{h}: {e}");
        }
        let dir = tmp_dir("icons-big");
        let r = load_or_fetch(&dir, 4151, |_| Ok(png_of(65, 32)), now());
        assert!(matches!(&r, Err(IconError::Failed(e)) if e.contains("too big")), "{r:?}");
        assert!(!cache_path(&dir, 4151).exists(), "not cached");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
