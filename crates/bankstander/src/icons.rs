//! Item icons from RuneLite, loaded on background threads and cached on disk as
//! `<cache>/item-icons/<id>.png`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use osrs_items::{IconError, ItemDb};

const WORKERS: usize = 4;
/// A failed icon is asked for again after this long (it may have been offline).
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Gets an item's PNG by id (RuneLite; tests use their own).
type Fetch = fn(i32) -> Result<Vec<u8>, IconError>;

struct Job {
    id: i32,
    ctx: egui::Context,
}

type Loaded = (i32, Result<egui::ColorImage, IconError>);

pub struct Icons {
    jobs: Sender<Job>,
    done: Receiver<Loaded>,
    textures: HashMap<i32, egui::TextureHandle>,
    pending: HashSet<i32>,
    /// When each icon last failed to load.
    failed: HashMap<i32, Instant>,
    /// Ids RuneLite has no icon for (404): never asked again this run.
    missing: HashSet<i32>,
}

impl Icons {
    /// Starts the worker threads; icons are cached under `cache_dir/item-icons`.
    pub fn new(cache_dir: &Path) -> Icons {
        Icons::with_fetch(cache_dir, osrs_items::fetch_icon)
    }

    fn with_fetch(cache_dir: &Path, fetch: Fetch) -> Icons {
        // The wiki pictures earlier builds cached; never read again. Best effort.
        let old = cache_dir.join("icons");
        std::thread::spawn(move || {
            if old.is_dir() {
                if let Err(e) = std::fs::remove_dir_all(&old) {
                    log::info!("removing the old icon cache {}: {e}", old.display());
                }
            }
        });
        let (jobs, job_rx) = channel::<Job>();
        let (done_tx, done) = channel::<Loaded>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..WORKERS {
            let job_rx = Arc::clone(&job_rx);
            let done_tx = done_tx.clone();
            let cache_dir = cache_dir.to_path_buf();
            std::thread::spawn(move || loop {
                let job = match job_rx.lock() {
                    Ok(rx) => match rx.recv() {
                        Ok(job) => job,
                        Err(_) => return,
                    },
                    Err(_) => return,
                };
                let result = load_or_fetch(&cache_dir, job.id, fetch).and_then(|png| decode(&png).map_err(IconError::Failed));
                if done_tx.send((job.id, result)).is_err() {
                    return;
                }
                job.ctx.request_repaint();
            });
        }
        Icons {
            jobs,
            done,
            textures: HashMap::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
            missing: HashSet::new(),
        }
    }

    /// The icon for `id`, or `None` while it loads, if RuneLite has none, if it failed
    /// (it is tried again after [`RETRY_AFTER`]), or if `db` doesn't know the item.
    /// Never blocks.
    pub fn texture(&mut self, ctx: &egui::Context, db: &ItemDb, id: i32) -> Option<egui::TextureHandle> {
        self.collect(ctx);
        if let Some(t) = self.textures.get(&id) {
            return Some(t.clone());
        }
        if self.pending.contains(&id) || self.missing.contains(&id) {
            return None;
        }
        if let Some(at) = self.failed.get(&id) {
            if at.elapsed() < RETRY_AFTER {
                return None;
            }
            self.failed.remove(&id);
        }
        db.get(id)?;
        if self.jobs.send(Job { id, ctx: ctx.clone() }).is_ok() {
            self.pending.insert(id);
        }
        None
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
        while let Ok((id, result)) = self.done.try_recv() {
            self.pending.remove(&id);
            match result {
                Ok(img) => {
                    let tex = ctx.load_texture(format!("item-{id}"), img, egui::TextureOptions::NEAREST);
                    self.textures.insert(id, tex);
                }
                Err(IconError::NotFound) => {
                    log::info!("icon {id}: RuneLite has none");
                    self.missing.insert(id);
                }
                Err(IconError::Failed(e)) => {
                    log::warn!("icon {id}: {e}");
                    self.failed.insert(id, Instant::now());
                }
            }
        }
    }
}

/// Returns the cached PNG of item `id`, or fetches it with `fetch` and caches it.
/// A failed cache write is not an error: the icon is still returned.
pub fn load_or_fetch(
    cache_dir: &Path,
    id: i32,
    fetch: impl Fn(i32) -> Result<Vec<u8>, IconError>,
) -> Result<Vec<u8>, IconError> {
    let path = cache_path(cache_dir, id);
    if let Ok(bytes) = std::fs::read(&path) {
        if !bytes.is_empty() {
            return Ok(bytes);
        }
    }
    let bytes = fetch(id)?;
    if let Err(e) = write_atomic(&path, &bytes) {
        log::warn!("caching icon {id}: {e}");
    }
    Ok(bytes)
}

/// Where item `id`'s icon is cached: `<cache>/item-icons/<id>.png`.
pub fn cache_path(cache_dir: &Path, id: i32) -> PathBuf {
    cache_dir.join("item-icons").join(format!("{id}.png"))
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

fn decode(png: &[u8]) -> Result<egui::ColorImage, String> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|e| format!("bad png: {e}"))?
        .to_rgba8();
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

    #[test]
    fn fetches_once_then_uses_cache() {
        let dir = tmp_dir("icons");
        let calls = Cell::new(0);
        let fetch = |id: i32| {
            calls.set(calls.get() + 1);
            assert_eq!(id, 5341);
            Ok(vec![1, 2, 3])
        };
        assert_eq!(load_or_fetch(&dir, 5341, fetch).unwrap(), vec![1, 2, 3]);
        assert_eq!(std::fs::read(dir.join("item-icons").join("5341.png")).unwrap(), vec![1, 2, 3]);
        assert_eq!(load_or_fetch(&dir, 5341, fetch).unwrap(), vec![1, 2, 3]);
        assert_eq!(calls.get(), 1);
        // No temp files left behind.
        assert_eq!(std::fs::read_dir(dir.join("item-icons")).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fetch_error_is_not_cached() {
        let dir = tmp_dir("icons-err");
        let r = load_or_fetch(&dir, 1, |_| Err(IconError::Failed("offline".into())));
        assert_eq!(r.unwrap_err(), IconError::Failed("offline".into()));
        assert!(!cache_path(&dir, 1).exists());
        let r = load_or_fetch(&dir, 1004, |_| Err(IconError::NotFound));
        assert_eq!(r.unwrap_err(), IconError::NotFound);
        assert!(!cache_path(&dir, 1004).exists());
    }

    #[test]
    fn not_found_icon_not_retried() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn none(_: i32) -> Result<Vec<u8>, IconError> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err(IconError::NotFound)
        }
        let dir = tmp_dir("icons-404");
        let mut icons = Icons::with_fetch(&dir, none);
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

    #[test]
    fn failed_icon_is_retried_after_a_while() {
        let dir = tmp_dir("icons-retry");
        let mut icons = Icons::new(&dir);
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
    fn old_wiki_icon_cache_is_removed() {
        let dir = tmp_dir("icons-old");
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(dir.join("icons").join("Ranarr_seed_5.png"), b"x").unwrap();
        let _icons = Icons::new(&dir);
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
}
