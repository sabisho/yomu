//! Reader runtime state, continuous layout cache, spread plan, and animation state.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

use gpui_kit::{RenderImage, SharedString};
use yomu::{
    archive::SourceKind,
    layout::{
        self, Arrive, FitMode, PageClassification, PageLayout, ReadingDirection, SpreadPages,
        SpreadPlan, Viewport, VisualSpread,
    },
    library::{Book, PageSpreadOverride, Settings},
    motion::{self, HorizontalSwipe, KineticScroll, PageTransition},
    vim::Vim,
};

/// A decoded page, drawn at a size we compute ourselves (see `yomu::layout`).
pub struct Page {
    pub image: Arc<RenderImage>,
    /// Dimensions of the original image, which is what fit modes are computed from.
    pub orig: (u32, u32),
    /// Decode tier (longest side in pixels) this image was made at.
    pub tier: u32,
    /// Memory the decoded pixels take (BGRA), for the cache budget.
    pub bytes: u64,
}

/// Secondary page for dual-page spreads that is sliding out during a page turn.
#[derive(Clone)]
pub struct OutgoingSecond {
    pub image: Arc<RenderImage>,
    pub display: (f32, f32),
    pub origin: (f32, f32),
}

/// The page (or spread) that is sliding out during a page turn, frozen as it was when the turn began.
#[derive(Clone)]
pub struct Outgoing {
    pub image: Arc<RenderImage>,
    pub display: (f32, f32),
    pub origin: (f32, f32),
    pub second: Option<OutgoingSecond>,
}

#[derive(Clone, Copy)]
pub struct Drag {
    pub start: (f32, f32),
    pub off0: (f32, f32),
    pub moved: bool,
    pub last_at: (f32, f32),
}

/// State of the book that is currently open.
#[derive(Debug, Clone, Default)]
pub struct ContinuousLayoutCache {
    pub width: f32,
    pub zoom: f32,
    pub webcomics: bool,
    pub layout_version: u64,
    pub total: usize,
    pub tops: Vec<f32>,
    pub heights: Vec<f32>,
    pub bottoms: Vec<f32>,
    pub total_height: f32,
}

/// Cached formatted page counter string to eliminate per-frame allocations during reading.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedPageCounter {
    pub primary: usize,
    pub secondary: Option<usize>,
    pub total: usize,
    pub formatted: SharedString,
}

pub struct Reader {
    pub book_id: String,
    pub book_title: SharedString,
    pub path: PathBuf,
    pub kind: SourceKind,
    /// `None` while the page list is still being read from disk.
    pub pages: Option<Arc<Vec<String>>>,
    /// Original dimensions are retained separately from decoded textures so continuous layout
    /// can keep stable geometry while pages are evicted from the image cache.
    pub orig_sizes: Vec<Option<(u32, u32)>>,
    pub(crate) portrait_pages: usize,
    pub(crate) landscape_pages: usize,
    pub(crate) typical_portrait: bool,
    pub page: usize,
    pub total: usize,
    pub layout_version: u64,
    pub continuous_cache: std::cell::RefCell<Option<ContinuousLayoutCache>>,
    pub page_str_cache: std::cell::RefCell<Option<CachedPageCounter>>,
    pub wanted_scratch: Vec<(usize, u32)>,

    pub fit: FitMode,
    /// Multiplier on top of the fit size; `1.0` is exactly the fit.
    pub zoom: f32,
    /// How far the page is scrolled from its top-left corner (what is drawn this frame).
    pub off: (f32, f32),
    /// Where `off` is gliding to. Equal to `off` when nothing is moving. Key and wheel-notch
    /// scrolling move this; edge checks and repeated presses accumulate on it, not on `off`.
    pub scroll_target: (f32, f32),
    /// Scroll position to apply once the new page's size is known.
    pub arrive: Option<Arrive>,
    pub viewport: Viewport,

    /// Page layout mode: single page or double page spread.
    pub page_layout: PageLayout,
    /// Reading progression direction: right-to-left (manga) or left-to-right (western comics).
    pub reading_direction: ReadingDirection,
    /// In dual-page mode, display the first page as an isolated single cover spread.
    pub first_page_is_cover: bool,
    /// Cached visual spread plan mapping logical pages to visual spreads.
    pub spread_plan: SpreadPlan,
    /// Manual overrides for double-page spread classification: archive entry name -> override.
    pub spread_overrides: BTreeMap<String, PageSpreadOverride>,
    /// Configurable aspect ratio threshold to automatically classify an image as a double spread.
    pub spread_ratio_threshold: f32,

    /// The slide between pages, if one is running. At most one exists (no queue); a page turn
    /// that arrives mid-slide replaces it. Purely visual: `page` and the saved progress already
    /// point at the new page the moment you turn.
    pub transition: Option<PageTransition>,
    pub outgoing: Option<Outgoing>,
    /// The viewport the slide started in; resizing the window cancels it.
    pub transition_viewport: Viewport,
    /// Whether page turns and scrolling animate (the setting, unless the desktop asks for
    /// reduced motion).
    pub animate: bool,
    pub continuous: bool,
    pub webcomics: bool,
    /// Textures no longer shown, to be freed by the window on its next frame.
    pub released: Vec<Arc<RenderImage>>,
    pub entries_scratch: Vec<yomu::pagecache::Entry>,

    pub images: HashMap<usize, Page>,
    pub pending: HashSet<usize>,
    pub cancellations: HashMap<usize, Arc<std::sync::atomic::AtomicBool>>,
    pub init_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub probe_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub failed: HashMap<usize, String>,
    pub error: Option<String>,
    pub rar_session: Option<Arc<yomu::archive::RarSession>>,

    pub vim: Vim,
    pub drag: Option<Drag>,
    pub kinetic: KineticScroll,
    pub swipe: HorizontalSwipe,
    /// Where `''` jumps back to.
    pub back_page: Option<usize>,
    pub show_info: bool,
    pub last_sync_key: Option<ReaderSyncKey>,
}

/// Snapshot key for skipping redundant `sync_reader` eviction/prefetch planning on idle frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReaderSyncKey {
    pub page: usize,
    pub keep_start: usize,
    pub keep_end: usize,
    pub vp_width_bits: u32,
    pub vp_height_bits: u32,
    pub vp_scale_bits: u32,
    pub zoom_tier: u32,
    pub layout_version: u64,
    pub fit: FitMode,
    pub continuous: bool,
    pub images_len: usize,
    pub pending_len: usize,
    pub failed_len: usize,
}

impl Reader {
    pub fn new(book: &Book, settings: &Settings) -> Self {
        let zoom = if settings.remember_zoom {
            layout::clamp_zoom(settings.zoom)
        } else {
            1.0
        };
        let spread_plan = SpreadPlan::new(
            book.page_count,
            settings.page_layout,
            settings.first_page_is_cover,
            |_| PageClassification::Single,
        );
        let mut reader = Self {
            book_id: book.id.clone(),
            book_title: SharedString::from(book.title.clone()),
            path: book.path.clone(),
            kind: book.kind,
            pages: None,
            orig_sizes: Vec::new(),
            portrait_pages: 0,
            landscape_pages: 0,
            typical_portrait: true,
            page: book.current_page.min(book.page_count.saturating_sub(1)),
            total: book.page_count,
            layout_version: 0,
            continuous_cache: std::cell::RefCell::new(None),
            page_str_cache: std::cell::RefCell::new(None),
            wanted_scratch: Vec::with_capacity(16),
            fit: settings.fit,
            zoom,
            off: (0.0, 0.0),
            scroll_target: (0.0, 0.0),
            arrive: Some(Arrive::Start),
            viewport: Viewport::EMPTY,
            page_layout: settings.page_layout,
            reading_direction: settings.reading_direction,
            first_page_is_cover: settings.first_page_is_cover,
            spread_plan,
            spread_overrides: book.spread_overrides.clone(),
            spread_ratio_threshold: settings.spread_ratio_threshold,
            transition: None,
            outgoing: None,
            transition_viewport: Viewport::EMPTY,
            animate: settings.animate,
            continuous: settings.continuous || settings.webcomics,
            webcomics: settings.webcomics,
            released: Vec::new(),
            entries_scratch: Vec::new(),
            images: HashMap::new(),
            pending: HashSet::new(),
            cancellations: HashMap::new(),
            init_cancel: None,
            probe_cancel: None,
            failed: HashMap::new(),
            error: None,
            rar_session: None,
            vim: Vim::new(),
            drag: None,
            kinetic: KineticScroll::new(),
            swipe: HorizontalSwipe::new(),
            back_page: None,
            show_info: false,
            last_sync_key: None,
        };
        reader.rebuild_spread_plan();
        reader
    }

    pub fn current(&self) -> Option<&Page> {
        self.images.get(&self.page)
    }

    /// Original `(width, height)` dimensions for a page, preferring the decoded image
    /// and falling back to probed/cached metadata.
    pub fn page_orig_size(&self, ix: usize) -> Option<(f32, f32)> {
        self.images.get(&ix).map(Self::orig_of).or_else(|| {
            self.orig_sizes
                .get(ix)
                .and_then(|v| *v)
                .map(|(w, h)| (w as f32, h as f32))
        })
    }

    /// Whether dual-page spread mode is actively presenting on the current viewport.
    pub fn is_double_page_active(&self) -> bool {
        !self.continuous
            && self.page_layout.is_double()
            && layout::is_dual_spread_effective(&self.viewport)
    }

    /// Formatted page counter string (e.g. "2 / 10" in single-page/fallback or "2–3 / 10" in double-page spread).
    pub fn current_page_str(&self) -> SharedString {
        if self.total == 0 {
            return SharedString::from("0 / 0");
        }
        let (primary, secondary) = if self.is_double_page_active() {
            let spread = self.active_spread();
            (spread.primary, spread.secondary)
        } else {
            (self.page, None)
        };

        let mut cache = self.page_str_cache.borrow_mut();
        if let Some(ref cached) = *cache
            && cached.primary == primary
            && cached.secondary == secondary
            && cached.total == self.total
        {
            return cached.formatted.clone();
        }

        let str = match secondary {
            Some(sec) => {
                let min_p = primary.min(sec) + 1;
                let max_p = primary.max(sec) + 1;
                SharedString::from(format!("{}–{} / {}", min_p, max_p, self.total))
            }
            None => SharedString::from(format!("{} / {}", primary + 1, self.total)),
        };

        *cache = Some(CachedPageCounter {
            primary,
            secondary,
            total: self.total,
            formatted: str.clone(),
        });
        str
    }

    /// Total number of visual spreads under current layout and page classifications.
    pub fn total_spreads(&self) -> usize {
        self.spread_plan.total_spreads()
    }

    /// Index of the current spread containing the reader's current page.
    pub fn current_spread_index(&self) -> usize {
        self.spread_plan.spread_index_for_page(self.page)
    }

    /// Computes the spread index for any given page.
    pub fn spread_index_for_page(&self, page: usize) -> usize {
        self.spread_plan.spread_index_for_page(page)
    }

    /// Logical pages for a given spread index.
    pub fn pages_for_spread(&self, spread_index: usize) -> Option<SpreadPages> {
        self.spread_plan.pages_for_spread(spread_index)
    }

    /// Logical pages in the currently active spread.
    pub fn active_spread(&self) -> SpreadPages {
        self.spread_plan
            .pages_for_spread(self.current_spread_index())
            .unwrap_or(SpreadPages::new(self.page, None))
    }

    /// Rebuilds the cached spread plan based on current layout, cover isolation, manual overrides,
    /// and detected image aspect ratios.
    pub fn rebuild_spread_plan(&mut self) {
        let threshold = self.spread_ratio_threshold;
        self.portrait_pages = 0;
        self.landscape_pages = 0;
        for orig in self.orig_sizes.iter().flatten() {
            if orig.1 > orig.0 {
                self.portrait_pages += 1;
            } else if orig.0 > orig.1 {
                self.landscape_pages += 1;
            }
        }
        self.typical_portrait =
            self.landscape_pages < 3 || self.portrait_pages >= self.landscape_pages;

        let orig_sizes = &self.orig_sizes;
        let overrides = &self.spread_overrides;
        let pages = self.pages.as_ref();
        let typical_portrait = self.typical_portrait;

        self.spread_plan = SpreadPlan::new(
            self.total,
            self.page_layout,
            self.first_page_is_cover,
            |ix| {
                if let Some(pages) = pages
                    && let Some(name) = pages.get(ix)
                    && let Some(manual) = overrides.get(name)
                {
                    match manual {
                        PageSpreadOverride::ForceSingle => return PageClassification::Single,
                        PageSpreadOverride::ForceSpread => return PageClassification::Spread,
                        PageSpreadOverride::Auto => {}
                    }
                }
                if let Some(Some(orig)) = orig_sizes.get(ix) {
                    layout::classify_image_aspect_ratio(orig.0, orig.1, threshold, typical_portrait)
                } else {
                    PageClassification::Single
                }
            },
        );
    }

    /// Classifies an individual page based on manual overrides or detected aspect ratio.
    pub fn classify_page(&self, ix: usize) -> PageClassification {
        if let Some(pages) = self.pages.as_ref()
            && let Some(name) = pages.get(ix)
            && let Some(manual) = self.spread_overrides.get(name)
        {
            match manual {
                PageSpreadOverride::ForceSingle => return PageClassification::Single,
                PageSpreadOverride::ForceSpread => return PageClassification::Spread,
                PageSpreadOverride::Auto => {}
            }
        }
        if let Some(Some(orig)) = self.orig_sizes.get(ix) {
            layout::classify_image_aspect_ratio(
                orig.0,
                orig.1,
                self.spread_ratio_threshold,
                self.typical_portrait,
            )
        } else {
            PageClassification::Single
        }
    }

    pub(crate) fn update_page_dimensions(&mut self, ix: usize, orig: (u32, u32)) -> bool {
        if ix >= self.orig_sizes.len() {
            return false;
        }
        let old_class = self.classify_page(ix);
        let old_typical_portrait = self.typical_portrait;
        let previous = self.orig_sizes.get(ix).copied().flatten();
        if previous == Some(orig) {
            return false;
        }

        if let Some((width, height)) = previous {
            if height > width {
                self.portrait_pages = self.portrait_pages.saturating_sub(1);
            } else if width > height {
                self.landscape_pages = self.landscape_pages.saturating_sub(1);
            }
        }
        if orig.1 > orig.0 {
            self.portrait_pages += 1;
        } else if orig.0 > orig.1 {
            self.landscape_pages += 1;
        }
        if let Some(size) = self.orig_sizes.get_mut(ix) {
            *size = Some(orig);
        }
        self.layout_version += 1;
        self.typical_portrait =
            self.landscape_pages < 3 || self.portrait_pages >= self.landscape_pages;

        old_typical_portrait != self.typical_portrait || self.classify_page(ix) != old_class
    }

    /// Active manual override for the reader's current page.
    pub fn current_spread_override(&self) -> PageSpreadOverride {
        if let Some(pages) = self.pages.as_ref()
            && let Some(name) = pages.get(self.page)
            && let Some(manual) = self.spread_overrides.get(name)
        {
            *manual
        } else {
            PageSpreadOverride::Auto
        }
    }

    /// Sets or clears a manual spread override for a page and updates the spread plan.
    pub fn set_spread_override(&mut self, page_index: usize, override_mode: PageSpreadOverride) {
        if let Some(pages) = self.pages.as_ref()
            && let Some(name) = pages.get(page_index)
        {
            if override_mode == PageSpreadOverride::Auto {
                self.spread_overrides.remove(name);
            } else {
                self.spread_overrides.insert(name.clone(), override_mode);
            }
            self.rebuild_spread_plan();
        }
    }

    /// Visual placement (left and right) for the active spread according to reading direction.
    pub fn active_visual_spread(&self) -> VisualSpread {
        layout::visual_spread(self.active_spread(), self.reading_direction)
    }

    pub fn ensure_continuous_cache(
        &self,
        vp: &Viewport,
    ) -> std::cell::Ref<'_, ContinuousLayoutCache> {
        let width = (vp.width * self.zoom).max(1.0);
        let is_valid = {
            if let Some(cache) = self.continuous_cache.borrow().as_ref() {
                (cache.width - width).abs() < 0.001
                    && (cache.zoom - self.zoom).abs() < 0.001
                    && cache.webcomics == self.webcomics
                    && cache.layout_version == self.layout_version
                    && cache.total == self.total
            } else {
                false
            }
        };

        if !is_valid {
            let gap = if self.webcomics {
                0.0
            } else {
                12.0 * self.zoom
            };
            let mut cache_ref = self.continuous_cache.borrow_mut();
            let cache = cache_ref.get_or_insert_with(ContinuousLayoutCache::default);
            cache.width = width;
            cache.zoom = self.zoom;
            cache.webcomics = self.webcomics;
            cache.layout_version = self.layout_version;
            cache.total = self.total;

            cache.tops.clear();
            cache.tops.reserve(self.total);
            cache.heights.clear();
            cache.heights.reserve(self.total);
            cache.bottoms.clear();
            cache.bottoms.reserve(self.total);

            let mut top = 0.0;
            for ix in 0..self.total {
                cache.tops.push(top);
                let (w, h) = self.orig_sizes.get(ix).and_then(|v| *v).unwrap_or((2, 3));
                let height = width * h as f32 / w.max(1) as f32;
                cache.heights.push(height);
                let bottom = top + height;
                cache.bottoms.push(bottom);
                top = bottom + gap;
            }
            cache.total_height = cache.bottoms.last().copied().unwrap_or(0.0);
        }

        std::cell::Ref::map(self.continuous_cache.borrow(), |c| c.as_ref().unwrap())
    }

    #[cfg(test)]
    pub fn continuous_layout(&self, vp: &Viewport) -> (Vec<f32>, Vec<f32>) {
        let cache = self.ensure_continuous_cache(vp);
        (cache.tops.clone(), cache.heights.clone())
    }

    pub fn continuous_total_height(&self, vp: &Viewport) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        self.ensure_continuous_cache(vp).total_height
    }

    #[allow(dead_code)]
    pub fn continuous_page_at(&self, y: f32, vp: &Viewport) -> usize {
        if self.total == 0 {
            return 0;
        }
        let cache = self.ensure_continuous_cache(vp);
        cache
            .bottoms
            .partition_point(|&b| b <= y)
            .min(self.total.saturating_sub(1))
    }

    pub fn continuous_visible_range(&self, low: f32, high: f32, vp: &Viewport) -> (usize, usize) {
        if self.total == 0 {
            return (0, 0);
        }
        let cache = self.ensure_continuous_cache(vp);
        let first = cache.bottoms.partition_point(|&b| b <= low);
        let last_idx = cache.tops.partition_point(|&t| t < high);
        if first >= self.total || last_idx == 0 || first >= last_idx {
            let clamped = first.min(self.total.saturating_sub(1));
            return (clamped, clamped);
        }
        let last = (last_idx - 1).min(self.total - 1);
        (first, last.max(first))
    }

    pub fn orig_of(page: &Page) -> (f32, f32) {
        (page.orig.0 as f32, page.orig.1 as f32)
    }

    /// Apply a pending page-turn arrival and clamp the scroll offset. Returns the display size
    /// of the current page, or `None` while it is still being decoded.
    pub fn settle(&mut self, vp: &Viewport) -> Option<(f32, f32)> {
        if self.continuous {
            if self.total == 0 {
                return None;
            }
            let width = (vp.width * self.zoom).max(1.0);
            let page = self.page.min(self.total - 1);
            let target_ready = (self.pages.is_some() || !self.orig_sizes.is_empty())
                && (self.orig_sizes.get(page).copied().flatten().is_some()
                    || self.failed.contains_key(&page));
            if target_ready && let Some(arrive) = self.arrive.take() {
                let (top, page_h) = {
                    let cache = self.ensure_continuous_cache(vp);
                    (cache.tops[page], cache.heights[page])
                };
                self.scroll_target.1 = match arrive {
                    Arrive::Start => top,
                    Arrive::End => (top + page_h - vp.height).max(0.0),
                };
                self.off = self.scroll_target;
            }
            let doc_height = {
                let cache = self.ensure_continuous_cache(vp);
                cache.total_height
            };
            let max_x = (width - vp.width).max(0.0);
            let max_y = (doc_height - vp.height).max(0.0);
            self.off.0 = self.off.0.clamp(0.0, max_x);
            self.off.1 = self.off.1.clamp(0.0, max_y);
            self.scroll_target.0 = self.scroll_target.0.clamp(0.0, max_x);
            self.scroll_target.1 = self.scroll_target.1.clamp(0.0, max_y);
            let current_h = if self.arrive.is_some() {
                let cache = self.ensure_continuous_cache(vp);
                cache.heights.get(page).copied().unwrap_or(0.0)
            } else {
                let mid_y = self.off.1 + vp.height * 0.5;
                let (resolved_page, h) = {
                    let cache = self.ensure_continuous_cache(vp);
                    let p = cache
                        .bottoms
                        .partition_point(|&b| b <= mid_y)
                        .min(self.total.saturating_sub(1));
                    let h = cache.heights.get(p).copied().unwrap_or(0.0);
                    (p, h)
                };
                self.page = resolved_page;
                h
            };
            return Some((width, current_h));
        }
        if self.is_double_page_active() {
            let vis = self.active_visual_spread();
            if let (Some(left_idx), Some(right_idx)) = (vis.left_page, vis.right_page) {
                let left_orig = self.page_orig_size(left_idx);
                let right_orig = self.page_orig_size(right_idx);
                let (lo, ro) = match (left_orig, right_orig) {
                    (Some(l), Some(r)) => (l, r),
                    (Some(l), None) => (l, l),
                    (None, Some(r)) => (r, r),
                    (None, None) => return None,
                };
                let (left_display, right_display) = layout::spread_display_sizes(
                    self.fit,
                    self.zoom,
                    lo,
                    ro,
                    layout::SPREAD_GAP,
                    vp,
                );
                let spread_size = (
                    left_display.0 + layout::SPREAD_GAP + right_display.0,
                    left_display.1.max(right_display.1),
                );
                let max =
                    layout::spread_max_offset(left_display, right_display, layout::SPREAD_GAP, vp);
                let both_ready = (left_orig.is_some() || self.failed.contains_key(&left_idx))
                    && (right_orig.is_some() || self.failed.contains_key(&right_idx));
                if both_ready {
                    if let Some(arrive) = self.arrive.take() {
                        self.set_scroll(layout::arrival_offset(arrive, max));
                    }
                } else if let Some(arrive) = self.arrive {
                    self.set_scroll(layout::arrival_offset(arrive, max));
                }
                self.off = layout::clamp_offset(self.off, spread_size, vp);
                self.scroll_target = layout::clamp_offset(self.scroll_target, spread_size, vp);
                return Some(spread_size);
            } else {
                let single_idx = vis.left_page.or(vis.right_page).unwrap_or(self.page);
                let orig = self.page_orig_size(single_idx)?;
                let display = layout::display_size(self.fit, self.zoom, orig, vp);
                let max = layout::max_offset(display, vp);
                if let Some(arrive) = self.arrive.take() {
                    self.set_scroll(layout::arrival_offset(arrive, max));
                }
                self.off = layout::clamp_offset(self.off, display, vp);
                self.scroll_target = layout::clamp_offset(self.scroll_target, display, vp);
                return Some(display);
            }
        }
        let orig = self.page_orig_size(self.page)?;
        let display = layout::display_size(self.fit, self.zoom, orig, vp);
        let max = layout::max_offset(display, vp);
        if let Some(arrive) = self.arrive.take() {
            self.set_scroll(layout::arrival_offset(arrive, max));
        }
        self.off = layout::clamp_offset(self.off, display, vp);
        self.scroll_target = layout::clamp_offset(self.scroll_target, display, vp);
        Some(display)
    }

    /// Jump the scroll position (no glide).
    pub fn set_scroll(&mut self, off: (f32, f32)) {
        self.off = off;
        self.scroll_target = off;
    }

    /// Hand a texture that is no longer drawn to the window to free, unless the page cache
    /// still holds it.
    pub fn release(&mut self, image: Arc<RenderImage>) {
        if !self
            .images
            .values()
            .any(|page| Arc::ptr_eq(&page.image, &image))
        {
            self.released.push(image);
        }
    }

    pub fn cancel_transition(&mut self) {
        self.transition = None;
        if let Some(outgoing) = self.outgoing.take() {
            self.release(outgoing.image);
            if let Some(sec) = outgoing.second {
                self.release(sec.image);
            }
        }
    }

    /// Start the slide for a page turn. Call *before* `page` changes: the page on screen right
    /// now is what slides out.
    ///
    /// No slide is started (and any running one is dropped) when animations are off, when the
    /// page on screen is not decoded yet, or when the window has no size. If a slide is already
    /// running it is replaced, never queued: the page that was sliding in takes over as the
    /// outgoing page from exactly where it is, so rapid turns stay smooth and cannot fall behind.
    /// Primary page index of the next (`forward = true`) or previous (`forward = false`)
    /// page/spread, or `None` if already at the boundary.
    pub fn neighbor_page(&self, forward: bool) -> Option<usize> {
        if self.total == 0 {
            return None;
        }
        if self.is_double_page_active() {
            let current_s = self.current_spread_index();
            let total_s = self.total_spreads();
            let target_s = if forward {
                (current_s + 1 < total_s).then_some(current_s + 1)
            } else {
                current_s.checked_sub(1)
            }?;
            self.pages_for_spread(target_s).map(|p| p.primary)
        } else if forward {
            (self.page + 1 < self.total).then_some(self.page + 1)
        } else {
            self.page.checked_sub(1)
        }
    }

    /// Whether swiping left (`dx < 0`) or right (`dx > 0`) has an adjacent page/spread,
    /// accounting for LTR vs RTL reading direction.
    pub fn can_swipe_directions(&self) -> (bool, bool) {
        let has_next = self.neighbor_page(true).is_some();
        let has_prev = self.neighbor_page(false).is_some();
        if self.reading_direction.is_rtl() {
            (has_prev, has_next)
        } else {
            (has_next, has_prev)
        }
    }

    pub fn begin_transition(&mut self, forward: bool, enabled: bool) {
        self.begin_transition_from(forward, enabled, 0.0);
    }

    /// Start the slide for a page turn, optionally continuing from an interactive 1:1 swipe
    /// offset `out_start` (in viewport widths). Call *before* `page` changes.
    pub fn begin_transition_from(&mut self, forward: bool, enabled: bool, out_start: f32) {
        let vp = self.viewport;
        if !enabled || vp.width < 1.0 || vp.height < 1.0 {
            self.cancel_transition();
            return;
        }

        let travel = if self.reading_direction.is_rtl() {
            -motion::travel(forward)
        } else {
            motion::travel(forward)
        };

        let make_transition = |current: Option<PageTransition>| -> PageTransition {
            if out_start.abs() > 1e-4 {
                PageTransition::from_drag(travel, out_start)
            } else if let Some(running) = current {
                running.interrupted_by(travel)
            } else {
                PageTransition::starting(travel)
            }
        };

        if self.is_double_page_active() {
            let vis = self.active_visual_spread();
            if let (Some(left_idx), Some(right_idx)) = (vis.left_page, vis.right_page) {
                let left_data = self
                    .images
                    .get(&left_idx)
                    .map(|p| (p.image.clone(), Self::orig_of(p)));
                let right_data = self
                    .images
                    .get(&right_idx)
                    .map(|p| (p.image.clone(), Self::orig_of(p)));
                let Some(((left_img, left_orig), (right_img, right_orig))) =
                    left_data.zip(right_data)
                else {
                    self.cancel_transition();
                    return;
                };
                let (left_display, right_display) = layout::spread_display_sizes(
                    self.fit,
                    self.zoom,
                    left_orig,
                    right_orig,
                    layout::SPREAD_GAP,
                    &vp,
                );
                let (left_pos, right_pos) = layout::spread_origins(
                    self.off,
                    left_display,
                    right_display,
                    layout::SPREAD_GAP,
                    &vp,
                );
                let next = make_transition(self.transition);
                if let Some(previous) = self.outgoing.take() {
                    self.release(previous.image);
                    if let Some(sec) = previous.second {
                        self.release(sec.image);
                    }
                }
                self.outgoing = Some(Outgoing {
                    image: left_img,
                    display: left_display,
                    origin: left_pos,
                    second: Some(OutgoingSecond {
                        image: right_img,
                        display: right_display,
                        origin: right_pos,
                    }),
                });
                self.transition = Some(next);
                self.transition_viewport = vp;
                return;
            }
        }

        let on_screen = self
            .current()
            .map(|page| (page.image.clone(), Self::orig_of(page)));
        let Some((image, orig)) = on_screen else {
            self.cancel_transition();
            return;
        };

        let display = layout::display_size(self.fit, self.zoom, orig, &vp);
        let origin = layout::origin(self.off, display, &vp);
        let next = make_transition(self.transition);
        if let Some(previous) = self.outgoing.take() {
            self.release(previous.image);
            if let Some(sec) = previous.second {
                self.release(sec.image);
            }
        }
        self.outgoing = Some(Outgoing {
            image,
            display,
            origin,
            second: None,
        });
        self.transition = Some(next);
        self.transition_viewport = vp;
    }

    /// Advance the slide and the scroll glide by `dt` seconds of real time. Returns whether
    /// another frame is needed; when it returns `false` nothing is moving and the window can
    /// stay idle.
    pub fn advance_animations(&mut self, dt: f32, vp: &Viewport) -> bool {
        let dt = motion::clamp_frame_dt(dt);

        let resized = vp.width != self.transition_viewport.width
            || vp.height != self.transition_viewport.height;
        let active_failed = if self.is_double_page_active() {
            let vis = self.active_visual_spread();
            match (vis.left_page, vis.right_page) {
                (Some(l), Some(r)) => self.failed.contains_key(&l) || self.failed.contains_key(&r),
                (Some(p), None) | (None, Some(p)) => self.failed.contains_key(&p),
                (None, None) => self.failed.contains_key(&self.page),
            }
        } else {
            self.failed.contains_key(&self.page)
        };
        if self.transition.is_some() && (resized || active_failed) {
            self.cancel_transition();
        }
        if !self.animate {
            self.cancel_transition();
            self.swipe.reset();
            self.kinetic.cancel_inertia();
            self.off = self.scroll_target;
            return false;
        }

        let mut animating = false;
        if self.swipe.step_settle(dt) {
            animating = true;
        }
        if let Some(mut transition) = self.transition {
            // The clock only runs once the new page can be shown, so a slow decode keeps the old
            // page on screen instead of showing a blank.
            let ready = if self.is_double_page_active() {
                let vis = self.active_visual_spread();
                if let (Some(l), Some(r)) = (vis.left_page, vis.right_page) {
                    self.images.contains_key(&l) && self.images.contains_key(&r)
                } else {
                    let single = vis.left_page.or(vis.right_page).unwrap_or(self.page);
                    self.images.contains_key(&single)
                }
            } else {
                self.current().is_some()
            };
            if ready {
                transition.advance(dt);
                if transition.is_done() {
                    self.transition = None;
                    if let Some(outgoing) = self.outgoing.take() {
                        self.release(outgoing.image);
                        if let Some(sec) = outgoing.second {
                            self.release(sec.image);
                        }
                    }
                } else {
                    self.transition = Some(transition);
                    animating = true;
                }
            }
        }

        // On macOS, native momentum events are dispatched directly by the OS window server.
        // Software stillness timeout is reserved for Linux and Windows (triggered by a coalesced timer).
        if !cfg!(target_os = "macos") && self.kinetic.is_awaiting_release() {
            let _ = self
                .kinetic
                .check_stillness_timeout(Instant::now(), self.animate);
        }

        let mut moving = false;
        if let Some((dx, dy)) = self.kinetic.step(dt) {
            let (max_w, max_h) = if self.continuous {
                let doc_height = self.continuous_total_height(vp);
                let w = (vp.width * self.zoom - vp.width).max(0.0);
                let h = (doc_height - vp.height).max(0.0);
                (w, h)
            } else if let Some(display) = self.settle(vp) {
                layout::max_offset(display, vp)
            } else {
                (0.0, 0.0)
            };

            let next_x = (self.off.0 + dx).clamp(0.0, max_w);
            let next_y = (self.off.1 + dy).clamp(0.0, max_h);

            self.kinetic.clamp_velocity(
                next_x == 0.0 || next_x == max_w,
                next_y == 0.0 || next_y == max_h,
            );

            self.off = (next_x, next_y);
            self.scroll_target = self.off;

            if self.kinetic.has_active_inertia() {
                moving = true;
            }
        } else {
            let (off, is_moving) = motion::step_scroll(self.off, self.scroll_target, dt);
            self.off = off;
            moving = is_moving;
        }

        animating || moving
    }

    /// Every texture this reader still owns, for freeing when the book closes.
    pub fn into_images(self) -> Vec<Arc<RenderImage>> {
        let mut images: Vec<_> = self.images.into_values().map(|page| page.image).collect();
        if let Some(outgoing) = self.outgoing {
            images.push(outgoing.image);
            if let Some(sec) = outgoing.second {
                images.push(sec.image);
            }
        }
        images.extend(self.released);
        images
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::reader::ReaderScrollHandle;
    use gpui_kit::component::scroll::ScrollbarHandle;
    use gpui_kit::{Bounds, point, px, size};
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::rc::Rc;
    use yomu::library::{Book, Settings};

    #[test]
    fn test_continuous_calculations_agree() {
        let book = Book {
            id: "b".into(),
            title: "Sample".into(),
            series: None,
            path: PathBuf::from("/tmp/sample.cbz"),
            kind: SourceKind::Archive,
            page_count: 10,
            current_page: 0,
            opened: false,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        let settings = Settings {
            continuous: true,
            ..Default::default()
        };
        let mut reader = Reader::new(&book, &settings);
        reader.orig_sizes = vec![Some((1000, 1500)); 10];
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };

        let (tops, heights) = reader.continuous_layout(&vp);
        let expected_total: f32 = tops.last().copied().unwrap() + heights.last().copied().unwrap();
        assert_eq!(reader.continuous_total_height(&vp), expected_total);

        for (ix, &top) in tops.iter().enumerate() {
            assert_eq!(reader.continuous_page_at(top + 1.0, &vp), ix);
        }

        let (first, last) = reader.continuous_visible_range(tops[2], tops[5] + 1.0, &vp);
        assert_eq!(first, 2);
        assert_eq!(last, 5);
    }

    #[test]
    fn test_continuous_cache_fuzzy_matches_naive_reference() {
        let mut reader = Reader::new(
            &Book {
                id: "test".into(),
                title: "Test".into(),
                series: None,
                path: PathBuf::from("/tmp/test.cbz"),
                kind: SourceKind::Archive,
                page_count: 50,
                current_page: 0,
                opened: false,
                added_at: 1,
                last_read: None,
                marks: BTreeMap::new(),
                spread_overrides: BTreeMap::new(),
                page_dimensions: Arc::default(),
                metadata: None,
            },
            &Settings {
                continuous: true,
                ..Default::default()
            },
        );

        let dims = [
            (1000, 1500),
            (1920, 1080),
            (2400, 1600),
            (1200, 1200),
            (800, 2400),
        ];
        reader.orig_sizes = (0..50).map(|i| Some(dims[i % dims.len()])).collect();

        let vp = Viewport {
            width: 1200.0,
            height: 900.0,
            scale: 1.0,
        };

        let naive_layout = |r: &Reader, vp: &Viewport| -> (Vec<f32>, Vec<f32>, f32) {
            let width = (vp.width * r.zoom).max(1.0);
            let gap = if r.webcomics { 0.0 } else { 12.0 * r.zoom };
            let mut tops = Vec::with_capacity(r.total);
            let mut heights = Vec::with_capacity(r.total);
            let mut top = 0.0;
            for ix in 0..r.total {
                tops.push(top);
                let (w, h) = r.orig_sizes.get(ix).and_then(|v| *v).unwrap_or((2, 3));
                let height = width * h as f32 / w.max(1) as f32;
                heights.push(height);
                top += height + gap;
            }
            let total = if tops.is_empty() {
                0.0
            } else {
                tops.last().unwrap() + heights.last().unwrap()
            };
            (tops, heights, total)
        };

        let naive_page_at = |r: &Reader, y: f32, vp: &Viewport| -> usize {
            let (tops, heights, _) = naive_layout(r, vp);
            for (ix, (&top, &height)) in tops.iter().zip(&heights).enumerate() {
                if y < top + height {
                    return ix;
                }
            }
            r.total.saturating_sub(1)
        };

        for zoom in [0.5, 1.0, 1.5, 2.5] {
            reader.zoom = zoom;
            for webcomics in [false, true] {
                reader.webcomics = webcomics;
                reader.layout_version += 1;

                let (ref_tops, ref_heights, ref_total) = naive_layout(&reader, &vp);
                let cached_total = reader.continuous_total_height(&vp);
                assert!(
                    (cached_total - ref_total).abs() < 0.01,
                    "cached total {cached_total} must match naive reference {ref_total} at zoom {zoom}"
                );

                let cache = reader.ensure_continuous_cache(&vp);
                for i in 0..reader.total {
                    assert!((cache.tops[i] - ref_tops[i]).abs() < 0.01);
                    assert!((cache.heights[i] - ref_heights[i]).abs() < 0.01);
                }

                for step in 0..=100 {
                    let y = ref_total * (step as f32 / 100.0);
                    let ref_page = naive_page_at(&reader, y, &vp);
                    let cached_page = reader.continuous_page_at(y, &vp);
                    assert_eq!(
                        cached_page, ref_page,
                        "page at y={y} (zoom={zoom}, webcomics={webcomics}) mismatch: cached={cached_page}, naive={ref_page}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_reader_scroll_handle_scrollbar_contract() {
        let sync = Rc::new(Cell::new(None));
        let handle = ReaderScrollHandle {
            bounds: Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(800.), px(600.)),
            },
            offset_y: 150.0,
            content_height: 2400.0,
            sync: sync.clone(),
            max_offset: 1800.0,
        };

        assert_eq!(handle.viewport_bounds(), handle.bounds);
        assert_eq!(handle.offset(), point(px(0.), px(-150.0)));
        assert_eq!(handle.content_size(), size(px(800.), px(2400.0)));

        handle.set_offset(point(px(0.), px(-500.0)));
        assert_eq!(sync.get(), Some(500.0));

        // Clamping to [0.0, max_offset]
        handle.set_offset(point(px(0.), px(-2500.0)));
        assert_eq!(sync.get(), Some(1800.0));

        handle.set_offset(point(px(0.), px(100.0)));
        assert_eq!(sync.get(), Some(0.0));
    }

    #[test]
    fn test_empty_archive_page_counter() {
        let book = Book {
            id: "empty".into(),
            title: "Empty Book".into(),
            series: None,
            path: PathBuf::from("/nonexistent/empty.cbz"),
            kind: SourceKind::Archive,
            page_count: 0,
            current_page: 0,
            opened: true,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        let settings = Settings::default();
        let reader = Reader::new(&book, &settings);
        assert_eq!(reader.total, 0);
        assert_eq!(reader.current_page_str().as_ref(), "0 / 0");
    }

    #[test]
    fn test_advance_animations_continuous_uses_passed_viewport_width() {
        let book = Book {
            id: "anim-vp".into(),
            title: "Viewport Test".into(),
            series: None,
            path: PathBuf::from("/nonexistent/anim.cbz"),
            kind: SourceKind::Archive,
            page_count: 1,
            current_page: 0,
            opened: true,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        let settings = Settings {
            continuous: true,
            ..Default::default()
        };
        let mut reader = Reader::new(&book, &settings);
        reader.pages = Some(Arc::new(vec!["001.png".into()]));
        reader.orig_sizes = vec![Some((1000, 1400))];
        reader.zoom = 2.0;
        // Stale cached viewport is smaller than the current viewport.
        reader.viewport = Viewport {
            width: 400.0,
            height: 300.0,
            scale: 1.0,
        };
        let now = std::time::Instant::now();
        reader
            .kinetic
            .push_motion(now - std::time::Duration::from_millis(16), 100.0, 0.0);
        reader.kinetic.push_motion(now, 100.0, 0.0);
        assert!(reader.kinetic.end_touch(Instant::now(), true));

        let current_vp = Viewport {
            width: 1200.0,
            height: 800.0,
            scale: 1.0,
        };
        reader.advance_animations(0.05, &current_vp);
        assert!(
            reader.off.0 > 0.0,
            "horizontal kinetic scroll must use current vp.width (1200*2 - 1200 = 1200), not stale self.viewport.width (400*2 - 1200 <= 0)"
        );
    }

    fn make_test_book(id: &str, pages: usize) -> Book {
        Book {
            id: id.into(),
            title: "Test Book".into(),
            series: None,
            path: PathBuf::from("/nonexistent/test.cbz"),
            kind: SourceKind::Archive,
            page_count: pages,
            current_page: 0,
            opened: true,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        }
    }

    #[test]
    fn test_advance_animations_cancels_on_primary_or_secondary_spread_failure() {
        let vp = Viewport {
            width: 1000.0,
            height: 800.0,
            scale: 1.0,
        };

        // Single-page primary failure cancels transition.
        let book_single = make_test_book("single-fail", 2);
        let single_settings = Settings {
            page_layout: PageLayout::Single,
            ..Default::default()
        };
        let mut r_single = Reader::new(&book_single, &single_settings);
        r_single.pages = Some(Arc::new(vec!["01.png".into(), "02.png".into()]));
        r_single.orig_sizes = vec![Some((800, 1200)), Some((800, 1200))];
        r_single.page = 1;
        r_single.transition = Some(motion::PageTransition::starting(1.0));
        r_single.transition_viewport = vp;
        assert!(r_single.transition.is_some());
        r_single.failed.insert(1, "decode error".into());
        r_single.advance_animations(0.016, &vp);
        assert!(r_single.transition.is_none());

        // Double-page secondary failure cancels transition even when primary succeeded.
        let book_double = make_test_book("double-fail", 3);
        let double_settings = Settings {
            page_layout: PageLayout::Double,
            first_page_is_cover: true,
            ..Default::default()
        };
        let mut r_double = Reader::new(&book_double, &double_settings);
        r_double.viewport = vp;
        r_double.pages = Some(Arc::new(vec![
            "01.png".into(),
            "02.png".into(),
            "03.png".into(),
        ]));
        r_double.orig_sizes = vec![Some((800, 1200)), Some((800, 1200)), Some((800, 1200))];
        r_double.rebuild_spread_plan();
        r_double.page = 1; // spread pairs pages 1 & 2
        r_double.transition = Some(motion::PageTransition::starting(1.0));
        r_double.transition_viewport = vp;
        assert!(r_double.transition.is_some());
        r_double.failed.insert(2, "secondary decode error".into());
        r_double.advance_animations(0.016, &vp);
        assert!(
            r_double.transition.is_none(),
            "transition must cancel when secondary spread page fails"
        );
    }

    #[test]
    fn test_settle_preserves_arrive_until_both_spread_dimensions_known_in_ltr_and_rtl() {
        let vp = Viewport {
            width: 1000.0,
            height: 600.0,
            scale: 1.0,
        };
        for dir in [ReadingDirection::LeftToRight, ReadingDirection::RightToLeft] {
            let book = make_test_book("spread-arrive", 3);
            let settings = Settings {
                page_layout: PageLayout::Double,
                reading_direction: dir,
                first_page_is_cover: true,
                fit: FitMode::Width,
                ..Default::default()
            };
            let mut reader = Reader::new(&book, &settings);
            reader.viewport = vp;
            reader.pages = Some(Arc::new(vec![
                "01.png".into(),
                "02.png".into(),
                "03.png".into(),
            ]));
            reader.orig_sizes = vec![Some((800, 1200)), None, None];
            reader.rebuild_spread_plan();
            reader.page = 1; // spread (1, 2)
            reader.arrive = Some(Arrive::End);

            // Both dimensions missing -> returns None and preserves Arrive::End
            assert!(reader.settle(&vp).is_none());
            assert_eq!(reader.arrive, Some(Arrive::End));

            // Only one dimension known -> settles provisionally, preserves Arrive::End
            reader.orig_sizes[1] = Some((800, 1200));
            assert!(reader.settle(&vp).is_some());
            assert_eq!(
                reader.arrive,
                Some(Arrive::End),
                "arrive must not be consumed before secondary spread dimension arrives ({dir:?})"
            );

            // Second dimension arrives (taller page!) -> applies Arrive::End with true spread height and consumes arrive
            reader.orig_sizes[2] = Some((800, 2400));
            let spread_size = reader.settle(&vp).unwrap();
            assert!(reader.arrive.is_none());
            let expected_max_y = (spread_size.1 - vp.height).max(0.0);
            assert!(
                (reader.off.1 - expected_max_y).abs() < 1.0,
                "Arrive::End must scroll to bottom of taller spread ({dir:?}): off.1={}, expected={expected_max_y}",
                reader.off.1
            );

            // Subsequent settle with Arrive::Start also works once consumed
            reader.arrive = Some(Arrive::Start);
            assert!(reader.settle(&vp).is_some());
            assert!(reader.arrive.is_none());
            assert_eq!(reader.off.1, 0.0);
        }
    }

    #[test]
    fn continuous_settle_preserves_arrive_until_target_dimensions_known() {
        let mut book = make_test_book("c1", 3);
        book.current_page = 2;
        book.opened = true;
        let settings = Settings {
            continuous: true,
            fit: FitMode::Width,
            ..Default::default()
        };
        let mut reader = Reader::new(&book, &settings);
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };

        // Before pages/orig_sizes are populated, settle must preserve Arrive::Start and page 2.
        assert!(reader.settle(&vp).is_some());
        assert_eq!(reader.arrive, Some(Arrive::Start));
        assert_eq!(reader.page, 2);

        // Once pages and target page dimensions arrive, settle consumes arrive and scrolls to page 2.
        reader.pages = Some(Arc::new(vec![
            "0.jpg".into(),
            "1.jpg".into(),
            "2.jpg".into(),
        ]));
        reader.orig_sizes = vec![Some((800, 1200)), Some((800, 1200)), Some((800, 1200))];
        reader.layout_version += 1;
        assert!(reader.settle(&vp).is_some());
        assert!(reader.arrive.is_none());
        assert_eq!(reader.page, 2);
        assert!(reader.off.1 > 1000.0);
    }
}
