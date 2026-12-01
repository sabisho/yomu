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

    fn touch(&mut self, key: u64) {
        if self.tail == Some(key) {
            return;
        }
        self.unlink(key);
        self.push_back(key);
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
        if self.items.contains_key(&key) {
            self.touch(key);
            let result = self.items.get(&key).and_then(|e| e.item.use_image(window));
            let new_bytes = Self::image_bytes(&result);
            if new_bytes > 0
                && let Some(entry) = self.items.get_mut(&key)
                && entry.bytes != new_bytes
            {
                self.total_bytes = self
                    .total_bytes
                    .saturating_sub(entry.bytes)
                    .saturating_add(new_bytes);
                entry.bytes = new_bytes;
            }
            if self.total_bytes > self.max_bytes {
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
