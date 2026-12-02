//! Bounded LRU cache for library and card cover images.
//!
//! Provides a bounded capacity implementation of GPUI's [`ImageCache`] trait.
//! When capacity is exceeded, the least-recently-used cover textures are evicted
//! and explicitly freed from window atlas textures via [`Window::drop_image`].

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext, Entity, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource,
    Window, hash,
};

/// Default capacity for the bounded cover cache (128 entries or 96 MiB, ~3.6x visible grid).
pub const DEFAULT_COVER_CACHE_CAPACITY: usize = 128;

/// Maximum decoded pixel memory retained by [`BoundedCoverCache`] before LRU eviction (96 MiB).
pub const DEFAULT_COVER_CACHE_MAX_BYTES: u64 = 96 * 1024 * 1024;

struct CacheEntry {
    item: ImageCacheItem,
    bytes: u64,
    prev: Option<u64>,
    next: Option<u64>,
}

/// Bounded LRU image cache for covers with O(1) lookup, touch, and eviction.
pub struct BoundedCoverCache {
    items: HashMap<u64, CacheEntry>,
    head: Option<u64>,
    tail: Option<u64>,
    capacity: usize,
    max_bytes: u64,
    total_bytes: u64,
}

impl BoundedCoverCache {
    /// Create a new bounded cover cache entity with the specified capacity.
    pub fn new(capacity: usize, cx: &mut App) -> Entity<Self> {
        let capacity = capacity.max(16);
        let cache = cx.new(|_cx| Self {
            items: HashMap::with_capacity(capacity),
            head: None,
            tail: None,
            capacity,
            max_bytes: DEFAULT_COVER_CACHE_MAX_BYTES,
            total_bytes: 0,
        });

        cx.observe_release(&cache, |this, cx| {
            this.clear_without_window(cx);
        })
        .detach();

        cache
    }

    fn unlink(&mut self, key: u64) {
        let Some(entry) = self.items.get(&key) else {
            return;
        };
        let prev = entry.prev;
        let next = entry.next;

        if let Some(p) = prev {
            if let Some(p_entry) = self.items.get_mut(&p) {
                p_entry.next = next;
            }
        } else {
            self.head = next;
        }

        if let Some(n) = next {
            if let Some(n_entry) = self.items.get_mut(&n) {
                n_entry.prev = prev;
            }
        } else {
            self.tail = prev;
        }

        if let Some(entry) = self.items.get_mut(&key) {
            entry.prev = None;
            entry.next = None;
        }
    }

    fn push_back(&mut self, key: u64) {
        let old_tail = self.tail;
        if let Some(entry) = self.items.get_mut(&key) {
            entry.prev = old_tail;
            entry.next = None;
        }
        if let Some(t) = old_tail {
            if let Some(t_entry) = self.items.get_mut(&t) {
                t_entry.next = Some(key);
            }
        } else {
            self.head = Some(key);
        }
        self.tail = Some(key);
    }

    fn touch(&mut self, key: u64) -> bool {
        if !self.items.contains_key(&key) {
            return false;
        }
        if self.tail == Some(key) {
            return true;
        }
        self.unlink(key);
        self.push_back(key);
        true
    }

    fn image_bytes(result: &Option<Result<Arc<RenderImage>, ImageCacheError>>) -> u64 {
        match result {
            Some(Ok(img)) => {
                let sz = img.size(0);
                u64::from(sz.width.0.max(0) as u32)
                    .saturating_mul(u64::from(sz.height.0.max(0) as u32))
                    .saturating_mul(4)
            }
            _ => 0,
        }
    }

    /// Load an image using O(1) LRU tracking and bounded eviction.
    pub fn load(
        &mut self,
        source: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = hash(source);

        // Cache hit: O(1) bump key to the tail (most recently used)
        if self.touch(key) {
            let mut exceeded_budget = false;
            let result = if let Some(entry) = self.items.get_mut(&key) {
                let result = entry.item.use_image(window);
                if entry.bytes == 0 {
                    let new_bytes = Self::image_bytes(&result);
                    if new_bytes > 0 {
                        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
                        entry.bytes = new_bytes;
                        exceeded_budget = self.total_bytes > self.max_bytes;
                    }
                }
                result
            } else {
                None
            };
            if exceeded_budget {
                self.make_room(Some(window), cx);
            }
            return result;
        }

        self.make_room(Some(window), cx);

        let new_item = ImageCacheItem::new(source, cx);
        let result = new_item.use_image(window);
        let bytes = Self::image_bytes(&result);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.items.insert(
            key,
            CacheEntry {
                item: new_item,
                bytes,
                prev: None,
                next: None,
            },
        );
        self.push_back(key);

        result
    }

    /// Insert an image cache item directly without requiring a window layout/paint context.
    #[cfg(test)]
    pub fn insert_item(&mut self, key: u64, item: ImageCacheItem, cx: &mut App) {
        self.remove_key(key, None, cx);
        self.make_room(None, cx);
        self.items.insert(
            key,
            CacheEntry {
                item,
                bytes: 0,
                prev: None,
                next: None,
            },
        );
        self.push_back(key);
    }

    fn make_room(&mut self, window: Option<&mut Window>, cx: &mut App) {
        let mut window = window;
        while self.items.len() >= self.capacity
            || (self.total_bytes > self.max_bytes && self.items.len() > 16)
        {
            let Some(oldest_key) = self.head else {
                break;
            };
            self.unlink(oldest_key);
            if let Some(entry) = self.items.remove(&oldest_key) {
                self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
                Self::drop_item(entry.item, window.as_deref_mut(), cx);
            }
        }
    }

    #[cfg(test)]
    fn remove_key(&mut self, key: u64, window: Option<&mut Window>, cx: &mut App) {
        self.unlink(key);
        if let Some(entry) = self.items.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
            Self::drop_item(entry.item, window, cx);
        }
    }

    fn drop_item(item: ImageCacheItem, window: Option<&mut Window>, cx: &mut App) {
        if let Some(Ok(image)) = item.get() {
            cx.drop_image(image, window);
        }
    }

    fn clear_items(&mut self, window: Option<&mut Window>, cx: &mut App) {
        let mut window = window;
        for (_, entry) in self.items.drain() {
            Self::drop_item(entry.item, window.as_deref_mut(), cx);
        }
        self.total_bytes = 0;
        self.head = None;
        self.tail = None;
    }

    /// Number of items currently tracked in the cache.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the cache contains zero items.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Configured maximum capacity.
    #[cfg(test)]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Override the maximum byte budget for deterministic eviction testing.
    #[cfg(test)]
    pub fn set_max_bytes(&mut self, max_bytes: u64) {
        self.max_bytes = max_bytes;
    }

    /// Current tracked decoded pixel byte usage.
    #[cfg(test)]
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Trim the cache to at most `max_entries` and `max_bytes` when entering the reader,
    /// releasing LRU covers from both CPU RAM and GPU atlas VRAM while keeping the most
    /// recently viewed library covers hot for instant return.
    pub fn trim_for_reader(
        &mut self,
        max_entries: usize,
        max_bytes: u64,
        window: &mut Window,
        cx: &mut App,
    ) {
        while self.items.len() > max_entries
            || (self.total_bytes > max_bytes && !self.items.is_empty())
        {
            let Some(oldest_key) = self.head else {
                break;
            };
            self.unlink(oldest_key);
            if let Some(entry) = self.items.remove(&oldest_key) {
                self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
                Self::drop_item(entry.item, Some(window), cx);
            }
        }
    }

    /// Clear all cached items and release their textures without a current window.
    pub fn clear_without_window(&mut self, cx: &mut App) {
        self.clear_items(None, cx);
    }
}

impl ImageCache for BoundedCoverCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        BoundedCoverCache::load(self, resource, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, VisualTestContext, div};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct CacheTestView {
        cache: Entity<BoundedCoverCache>,
        to_load: Vec<Resource>,
        last_results: Vec<Option<Result<Arc<RenderImage>, ImageCacheError>>>,
    }

    impl Render for CacheTestView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.last_results = self
                .to_load
                .iter()
                .map(|res| self.cache.update(cx, |c, cx| c.load(res, window, cx)))
                .collect();
            div()
        }
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "yomu_cover_cache_test_{prefix}_{}_{}",
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }

        fn write_tiny_png(&self, name: &str, r: u8) -> Resource {
            let path = self.0.join(name);
            let img = image::RgbaImage::from_pixel(32, 32, image::Rgba([r, 128, 255, 255]));
            img.save(&path).expect("save tiny png");
            Resource::from(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn setup_cache_view(
        capacity: usize,
        cx: &mut TestAppContext,
    ) -> (
        Entity<CacheTestView>,
        Entity<BoundedCoverCache>,
        &mut VisualTestContext,
    ) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let cache = BoundedCoverCache::new(capacity, cx);
            CacheTestView {
                cache,
                to_load: Vec::new(),
                last_results: Vec::new(),
            }
        });
        let cache = view.read_with(cx, |v, _| v.cache.clone());
        (view, cache, cx)
    }

    fn load_until_ready(
        view: &Entity<CacheTestView>,
        cx: &mut VisualTestContext,
        resources: Vec<Resource>,
    ) {
        let count = resources.len();
        view.update(cx, |v, cx| {
            v.to_load = resources;
            v.last_results.clear();
            cx.notify();
        });
        for _ in 0..20 {
            view.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });
            let all_ok = view.read_with(cx, |v, _| {
                v.last_results.len() == count
                    && v.last_results.iter().all(|r| matches!(r, Some(Ok(_))))
            });
            if all_ok {
                return;
            }
            cx.run_until_parked();
        }
        let results_ok = view.read_with(cx, |v, _| {
            v.last_results.len() == count && v.last_results.iter().all(|r| matches!(r, Some(Ok(_))))
        });
        assert!(results_ok, "expected all {count} cover images to decode");
    }

    #[gpui_kit::test]
    fn test_cover_cache_load_tracks_decoded_bytes(cx: &mut TestAppContext) {
        let temp = TempDirGuard::new("load");
        let res = temp.write_tiny_png("cover.png", 42);

        let (view, cache, cx) = setup_cache_view(32, cx);
        load_until_ready(&view, cx, vec![res]);

        cache.read_with(cx, |c, _| {
            assert_eq!(c.len(), 1);
            assert!(
                c.total_bytes() > 0,
                "total_bytes must be > 0 after loading a decoded cover"
            );
            // 32x32 RGBA = 4096 bytes
            assert_eq!(c.total_bytes(), 32 * 32 * 4);
        });
    }

    #[gpui_kit::test]
    fn test_cover_cache_byte_budget_eviction(cx: &mut TestAppContext) {
        let temp = TempDirGuard::new("byte_budget");
        let resources: Vec<Resource> = (0..18)
            .map(|i| temp.write_tiny_png(&format!("cover_{i}.png"), i as u8))
            .collect();

        let (view, cache, cx) = setup_cache_view(64, cx);

        // Each 32x32 RGBA cover is 4096 bytes. Set max_bytes to 16 * 4096 so that
        // loading 18 covers (> 16 items and > max_bytes) triggers byte-budget eviction.
        let max_bytes = 16 * 32 * 32 * 4;
        cache.update(cx, |c, _| {
            c.set_max_bytes(max_bytes);
        });

        for res in &resources {
            load_until_ready(&view, cx, vec![res.clone()]);
        }

        // Trigger a hit on the newest entry so any final byte update is accounted for
        // and make_room runs if needed.
        load_until_ready(&view, cx, vec![resources[17].clone()]);

        cache.read_with(cx, |c, _| {
            assert!(
                c.total_bytes() > 0 && c.total_bytes() <= max_bytes,
                "total_bytes ({}) must be in (0, {max_bytes}]",
                c.total_bytes()
            );
            assert!(
                c.len() >= 16 && c.len() < 18,
                "expected older entries to be evicted when exceeding byte budget, len={}",
                c.len()
            );
            // Oldest entry should have been evicted, newest retained.
            assert!(!c.items.contains_key(&hash(&resources[0])));
            assert!(c.items.contains_key(&hash(&resources[17])));
        });
    }

    #[gpui_kit::test]
    fn test_cover_cache_trim_for_reader_preserves_lru_order(cx: &mut TestAppContext) {
        let temp = TempDirGuard::new("trim_lru");
        let r0 = temp.write_tiny_png("c0.png", 10);
        let r1 = temp.write_tiny_png("c1.png", 20);
        let r2 = temp.write_tiny_png("c2.png", 30);
        let r3 = temp.write_tiny_png("c3.png", 40);

        let (view, cache, cx) = setup_cache_view(32, cx);

        for res in [&r0, &r1, &r2, &r3] {
            load_until_ready(&view, cx, vec![res.clone()]);
        }

        // Touch r0 (the oldest entry) via load so r1 becomes the oldest untouched entry.
        // LRU order from oldest to newest becomes: r1, r2, r3, r0.
        load_until_ready(&view, cx, vec![r0.clone()]);

        // Trim to at most 2 entries and 2 * 4096 bytes.
        let max_bytes = 2 * 32 * 32 * 4;
        cx.update(|window, cx| {
            cache.update(cx, |c, cx| {
                c.trim_for_reader(2, max_bytes, window, cx);
            });
        });

        cache.read_with(cx, |c, _| {
            assert!(c.len() <= 2, "len ({}) must be <= 2", c.len());
            assert!(
                c.total_bytes() <= max_bytes,
                "total_bytes ({}) must be <= {max_bytes}",
                c.total_bytes()
            );
            assert!(
                !c.items.contains_key(&hash(&r1)),
                "oldest untouched entry r1 should be evicted"
            );
            assert!(
                !c.items.contains_key(&hash(&r2)),
                "second oldest untouched entry r2 should be evicted"
            );
            assert!(
                c.items.contains_key(&hash(&r3)),
                "recent entry r3 should be retained"
            );
            assert!(
                c.items.contains_key(&hash(&r0)),
                "recently touched entry r0 should be retained"
            );
        });
    }
}
