//! Bounded low-priority background preloader for upcoming/previous wallpapers.
//! Prefers Windows OS file-cache prewarming (0 process RAM) and caps decoded RAM
//! strictly at 8 MB, exiting the idle worker thread when no work remains.

use litewall_win::fileio;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

pub const MAX_PRELOAD_ITEMS: usize = 2;
pub const MAX_PRELOAD_RAM_BYTES: usize = 8 * 1024 * 1024;
const VIDEO_PREWARM_HEAD_BYTES: usize = 4 * 1024 * 1024;
const VIDEO_PREWARM_TAIL_BYTES: usize = 512 * 1024;
const FILE_PREWARM_MAX_BYTES: usize = 8 * 1024 * 1024;
const PRELOAD_IDLE_EXIT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub enum PreloadedAsset {
    Image {
        pixels: Arc<Vec<u8>>,
        width: u32,
        height: u32,
    },
    Gif {
        frames: Vec<Arc<Vec<u8>>>,
        delays_100ns: Vec<i64>,
        width: u32,
        height: u32,
    },
    VideoWarmed,
    FileWarmed,
}

#[derive(Clone)]
struct CachedEntry {
    asset: PreloadedAsset,
    ram_bytes: usize,
    size: u64,
    modified: u64,
}

#[derive(Default)]
struct WorkerQueue {
    targets: Vec<(String, String)>,
    pending: bool,
}

struct PreloaderShared {
    cache: Mutex<HashMap<String, CachedEntry>>,
    queue: Mutex<WorkerQueue>,
    wake: Condvar,
    generation: AtomicU64,
    worker_alive: AtomicBool,
    stop: AtomicBool,
}

pub struct WallpaperPreloader {
    shared: Arc<PreloaderShared>,
    worker: Option<JoinHandle<()>>,
}

impl Default for WallpaperPreloader {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpaperPreloader {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(PreloaderShared {
                cache: Mutex::new(HashMap::new()),
                queue: Mutex::new(WorkerQueue::default()),
                wake: Condvar::new(),
                generation: AtomicU64::new(0),
                worker_alive: AtomicBool::new(false),
                stop: AtomicBool::new(false),
            }),
            worker: None,
        }
    }

    fn ensure_worker(&mut self) {
        if self.worker.is_some() && self.shared.worker_alive.load(Ordering::Acquire) {
            return;
        }
        if let Some(prev) = self.worker.take() {
            let _ = prev.join();
        }
        self.shared.worker_alive.store(true, Ordering::Release);
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("litewall-preload".into())
            .spawn(move || preloader_worker(shared))
            .ok();
        if spawned.is_none() {
            self.shared.worker_alive.store(false, Ordering::Release);
        }
        self.worker = spawned;
    }

    pub fn request(&mut self, targets: Vec<(String, String)>) {
        let mut clean: Vec<(String, String)> = Vec::with_capacity(MAX_PRELOAD_ITEMS);
        for (path, kind) in targets {
            if path.is_empty() || path.starts_with(r"\\") {
                continue;
            }
            if clean
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(&path))
            {
                continue;
            }
            clean.push((path, kind));
            if clean.len() >= MAX_PRELOAD_ITEMS {
                break;
            }
        }
        if clean.is_empty() {
            self.clear();
            return;
        }
        self.ensure_worker();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        {
            let mut cache = self.shared.cache.lock().unwrap();
            cache.retain(|cached_path, _| {
                clean
                    .iter()
                    .any(|(p, _)| p.eq_ignore_ascii_case(cached_path))
            });
        }
        {
            let mut queue = self.shared.queue.lock().unwrap();
            queue.targets = clean;
            queue.pending = true;
        }
        self.shared.wake.notify_one();
    }

    pub fn take(&self, path: &str) -> Option<PreloadedAsset> {
        if path.is_empty() {
            return None;
        }
        let entry = {
            let mut cache = self.shared.cache.lock().unwrap();
            let key = cache
                .keys()
                .find(|k| k.eq_ignore_ascii_case(path))
                .cloned()?;
            cache.remove(&key)?
        };
        let facts = fileio::file_facts(Path::new(path)).ok()?;
        if facts.size != entry.size || facts.modified != entry.modified {
            return None;
        }
        Some(entry.asset)
    }

    pub fn clear(&self) {
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        {
            let mut queue = self.shared.queue.lock().unwrap();
            queue.targets.clear();
            queue.pending = false;
        }
        self.shared.cache.lock().unwrap().clear();
    }

    pub fn cached_bytes(&self) -> usize {
        self.shared
            .cache
            .lock()
            .unwrap()
            .values()
            .map(|e| e.ram_bytes)
            .sum()
    }
}

impl Drop for WallpaperPreloader {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.shared.cache.lock().unwrap().clear();
    }
}

fn preloader_worker(shared: Arc<PreloaderShared>) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let mut idle_since: Option<Instant> = None;
    loop {
        let (targets, gen) = {
            let mut queue = shared.queue.lock().unwrap();
            while !queue.pending && !shared.stop.load(Ordering::Acquire) {
                let cache_empty = shared.cache.lock().unwrap().is_empty();
                if cache_empty {
                    let started = *idle_since.get_or_insert_with(Instant::now);
                    let rem = PRELOAD_IDLE_EXIT.saturating_sub(started.elapsed());
                    if rem.is_zero() {
                        shared.worker_alive.store(false, Ordering::Release);
                        return;
                    }
                    let (guard, timed_out) = shared.wake.wait_timeout(queue, rem).unwrap();
                    queue = guard;
                    if !queue.pending
                        && !shared.stop.load(Ordering::Acquire)
                        && timed_out.timed_out()
                        && shared.cache.lock().unwrap().is_empty()
                    {
                        shared.worker_alive.store(false, Ordering::Release);
                        return;
                    }
                } else {
                    idle_since = None;
                    queue = shared.wake.wait(queue).unwrap();
                }
            }
            if shared.stop.load(Ordering::Acquire) {
                shared.worker_alive.store(false, Ordering::Release);
                return;
            }
            idle_since = None;
            queue.pending = false;
            (queue.targets.clone(), shared.generation.load(Ordering::Acquire))
        };

        for (path_str, kind) in &targets {
            if shared.stop.load(Ordering::Acquire)
                || shared.generation.load(Ordering::Acquire) != gen
            {
                break;
            }
            let path = Path::new(path_str);
            if !path.is_file() {
                continue;
            }
            let Ok(facts) = fileio::file_facts(path) else {
                continue;
            };
            let already_valid = {
                let cache = shared.cache.lock().unwrap();
                cache
                    .get(path_str)
                    .is_some_and(|e| e.size == facts.size && e.modified == facts.modified)
            };
            if already_valid {
                continue;
            }

            let current_used: usize = shared
                .cache
                .lock()
                .unwrap()
                .values()
                .map(|e| e.ram_bytes)
                .sum();
            let remaining = MAX_PRELOAD_RAM_BYTES.saturating_sub(current_used);

            let loaded = match kind.as_str() {
                "image" => preload_image(path, remaining),
                "gif" => preload_gif(path, remaining),
                _ => preload_video(path),
            };
            if shared.stop.load(Ordering::Acquire)
                || shared.generation.load(Ordering::Acquire) != gen
            {
                break;
            }
            if let Some((asset, ram_bytes)) = loaded {
                let mut cache = shared.cache.lock().unwrap();
                if shared.generation.load(Ordering::Acquire) != gen {
                    break;
                }
                let used: usize = cache.values().map(|e| e.ram_bytes).sum();
                if used.saturating_add(ram_bytes) <= MAX_PRELOAD_RAM_BYTES {
                    while cache.len() >= MAX_PRELOAD_ITEMS {
                        if let Some(evict_key) = cache
                            .keys()
                            .find(|k| !targets.iter().any(|(tp, _)| tp.eq_ignore_ascii_case(k)))
                            .cloned()
                            .or_else(|| cache.keys().next().cloned())
                        {
                            cache.remove(&evict_key);
                        } else {
                            break;
                        }
                    }
                    cache.insert(
                        path_str.clone(),
                        CachedEntry {
                            asset,
                            ram_bytes,
                            size: facts.size,
                            modified: facts.modified,
                        },
                    );
                }
            }
        }
    }
}

fn preload_image(path: &Path, remaining_budget: usize) -> Option<(PreloadedAsset, usize)> {
    let still = litewall_win::imaging::read_still(path, 3840, 2160).ok()?;
    let ram_bytes = still.pixels.len();
    if ram_bytes > remaining_budget {
        return warm_file_os_cache(path);
    }
    Some((
        PreloadedAsset::Image {
            pixels: Arc::new(still.pixels),
            width: still.width,
            height: still.height,
        },
        ram_bytes,
    ))
}

fn preload_gif(path: &Path, remaining_budget: usize) -> Option<(PreloadedAsset, usize)> {
    if let Ok(meta) = std::fs::metadata(path) {
        // Avoid decoding oversized GIFs into RAM only to discard them.
        if meta.len() > 2 * 1024 * 1024 || remaining_budget < 2 * 1024 * 1024 {
            return warm_file_os_cache(path);
        }
    }
    let anim = litewall_win::imaging::decode_gif(path).ok()?;
    let ram_bytes: usize = anim.frames.iter().map(|f| f.pixels.len()).sum();
    if ram_bytes > remaining_budget {
        return warm_file_os_cache(path);
    }
    let delays_100ns = anim
        .frames
        .iter()
        .map(|f| i64::from(f.delay_ms.max(20)) * 10_000)
        .collect();
    let frames = anim.frames.into_iter().map(|f| Arc::new(f.pixels)).collect();
    Some((
        PreloadedAsset::Gif {
            frames,
            delays_100ns,
            width: anim.width,
            height: anim.height,
        },
        ram_bytes,
    ))
}

fn warm_file_os_cache(path: &Path) -> Option<(PreloadedAsset, usize)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = len.min(FILE_PREWARM_MAX_BYTES);
    while left > 0 {
        let want = left.min(buf.len());
        let read = file.read(&mut buf[..want]).ok()?;
        if read == 0 {
            break;
        }
        left = left.saturating_sub(read);
    }
    Some((PreloadedAsset::FileWarmed, 0))
}

fn preload_video(path: &Path) -> Option<(PreloadedAsset, usize)> {
    // Warm header + moov container pages in the Windows file cache with zero persistent RAM/VRAM.
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = len.min(VIDEO_PREWARM_HEAD_BYTES);
    while left > 0 {
        let want = left.min(buf.len());
        let read = file.read(&mut buf[..want]).ok()?;
        if read == 0 {
            break;
        }
        left = left.saturating_sub(read);
    }
    if len > VIDEO_PREWARM_HEAD_BYTES {
        let tail_start = len.saturating_sub(VIDEO_PREWARM_TAIL_BYTES);
        if file.seek(SeekFrom::Start(tail_start as u64)).is_ok() {
            let mut tail_left = len - tail_start;
            while tail_left > 0 {
                let want = tail_left.min(buf.len());
                let read = file.read(&mut buf[..want]).ok()?;
                if read == 0 {
                    break;
                }
                tail_left = tail_left.saturating_sub(read);
            }
        }
    }
    Some((PreloadedAsset::VideoWarmed, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn preloader_caches_bounded_items_and_clears() {
        let temp = std::env::temp_dir().join(format!(
            "litewall_preload_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let v1 = temp.join("a.mp4");
        let v2 = temp.join("b.mp4");
        let v3 = temp.join("c.mp4");
        std::fs::write(&v1, vec![1u8; 2048]).unwrap();
        std::fs::write(&v2, vec![2u8; 2048]).unwrap();
        std::fs::write(&v3, vec![3u8; 2048]).unwrap();

        let mut preloader = WallpaperPreloader::new();
        preloader.request(vec![
            (v1.to_string_lossy().into_owned(), "video".into()),
            (v2.to_string_lossy().into_owned(), "video".into()),
            (v3.to_string_lossy().into_owned(), "video".into()),
        ]);

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut hit1 = None;
        let mut hit2 = None;
        while Instant::now() < deadline {
            if hit1.is_none() {
                hit1 = preloader.take(&v1.to_string_lossy());
            }
            if hit2.is_none() {
                hit2 = preloader.take(&v2.to_string_lossy());
            }
            if hit1.is_some() && hit2.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(hit1, Some(PreloadedAsset::VideoWarmed)));
        assert!(matches!(hit2, Some(PreloadedAsset::VideoWarmed)));
        // Third item exceeded MAX_PRELOAD_ITEMS (2) so it must not be cached.
        assert!(preloader.take(&v3.to_string_lossy()).is_none());

        preloader.request(vec![(v1.to_string_lossy().into_owned(), "video".into())]);
        std::thread::sleep(Duration::from_millis(50));
        preloader.clear();
        assert_eq!(preloader.cached_bytes(), 0);
        assert!(preloader.take(&v1.to_string_lossy()).is_none());

        // Stale cache invalidation when file size changes
        preloader.request(vec![(v1.to_string_lossy().into_owned(), "video".into())]);
        let wait = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait {
            let count = preloader.shared.cache.lock().unwrap().len();
            if count > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::write(&v1, vec![9u8; 4096]).unwrap();
        assert!(preloader.take(&v1.to_string_lossy()).is_none());

        drop(preloader);
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn preloader_caps_ram_at_8mb_and_warms_oversized_assets_in_os_cache() {
        assert_eq!(MAX_PRELOAD_RAM_BYTES, 8 * 1024 * 1024);
        let temp = std::env::temp_dir().join(format!(
            "litewall_preload_cap_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let big_gif = temp.join("huge.gif");
        std::fs::write(&big_gif, vec![0u8; 3 * 1024 * 1024]).unwrap();

        let (asset, ram_bytes) = preload_gif(&big_gif, MAX_PRELOAD_RAM_BYTES).expect("warm fallback");
        assert!(matches!(asset, PreloadedAsset::FileWarmed));
        assert_eq!(ram_bytes, 0);

        let _ = std::fs::remove_dir_all(&temp);
    }
}
