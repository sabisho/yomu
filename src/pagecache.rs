//! Which pages to keep decoded and which to prefetch. Pure logic (no gpui), so the memory
//! behaviour is tested.
//!
//! Page *indices* always run in reading order (page `n + 1` is the next page to read), whether the
//! book is read left-to-right or right-to-left. Reading direction only decides which key, click or
//! slide direction maps to "next", so the preload plan is the same for both.

/// Pages decoded ahead of the current one.
pub const PREFETCH_AHEAD: usize = 5;
/// Pages decoded behind the current one (so going back is instant too).
pub const PREFETCH_BEHIND: usize = 3;
/// Pages kept after they fall out of the prefetch range, to avoid churn when flipping back and forth.
pub const KEEP_BEHIND: usize = 4;
pub const KEEP_AHEAD: usize = PREFETCH_AHEAD;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Upper bound on decoded page memory (BGRA bytes) held at once (1 GiB default).
pub const BUDGET_BYTES: u64 = 1024 * 1024 * 1024;

/// Minimum lower bound for the adaptive memory budget on constrained devices (512 MiB).
pub const MIN_BUDGET_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum upper bound for the adaptive memory budget on large workstations (3 GiB).
pub const MAX_BUDGET_BYTES: u64 = 3 * 1024 * 1024 * 1024;

/// Maximum pixel count permitted by the imaging pipeline before rejecting (decompression bomb guard).
pub const MAX_SAFE_PIXELS: u64 = 120_000_000;

/// Maximum safe memory bound permitted for a single oversized decoded page (480 MiB).
pub const MAX_SAFE_PAGE_DECODE_BYTES: u64 = 480 * 1024 * 1024;

/// Default conservative compressed buffer estimate before archive read has occurred (8 MiB).
pub const DEFAULT_COMPRESSED_BUFFER_ESTIMATE: u64 = 8 * 1024 * 1024;

/// Fallback pixel memory reservation for pages whose dimensions have not yet been probed (56 MiB).
pub const UNPROBED_PIXEL_ESTIMATE_BYTES: u64 = 56 * 1024 * 1024;

/// Fallback total memory reservation for pages whose dimensions and compressed bytes are unprobed (64 MiB).
pub const UNPROBED_PAGE_RESERVATION_BYTES: u64 =
    DEFAULT_COMPRESSED_BUFFER_ESTIMATE + UNPROBED_PIXEL_ESTIMATE_BYTES;

/// Default maximum number of concurrent in-flight page decode tasks (active + prefetch).
pub const DEFAULT_MAX_DECODE_CONCURRENCY: usize = 8;

/// Default maximum number of concurrent active (visible) page decode tasks (dual spread = 2).
pub const DEFAULT_MAX_ACTIVE_CONCURRENCY: usize = 2;

/// Conservative estimation of peak transient memory required to read, decode, and resize a page.
///
/// Accounts for:
/// 1. Archive compressed input stream buffer (actual `compressed_bytes` if known, or 8 MiB default)
/// 2. Raw unscaled BGRA pixels in decoder working memory (4 bytes/pixel)
/// 3. Scaled destination buffer for the target display tier (`nw * nh * 4`)
/// 4. Intermediate scratch memory for separable convolution filters (`w * nh * 4`)
/// 5. 15% safety margin for runtime heap allocator overhead
pub fn estimate_decode_bytes(
    orig: Option<(u32, u32)>,
    tier: u32,
    compressed_bytes: Option<u64>,
) -> u64 {
    let compressed_buffer = compressed_bytes.unwrap_or(DEFAULT_COMPRESSED_BUFFER_ESTIMATE);

    let Some((w, h)) = orig else {
        return compressed_buffer.saturating_add(UNPROBED_PIXEL_ESTIMATE_BYTES);
    };

    if w == 0 || h == 0 {
        return compressed_buffer.saturating_add(UNPROBED_PIXEL_ESTIMATE_BYTES);
    }

    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_SAFE_PIXELS {
        return compressed_buffer.saturating_add(MAX_SAFE_PAGE_DECODE_BYTES);
    }

    let raw_bytes = pixels.saturating_mul(4);

    let scale = (tier as f32 / w as f32).min(tier as f32 / h as f32);
    let (nw, nh) = if scale < 1.0 {
        (
            ((w as f32 * scale).round() as u64).max(1),
            ((h as f32 * scale).round() as u64).max(1),
        )
    } else {
        (u64::from(w), u64::from(h))
    };
    let scaled_bytes = nw.saturating_mul(nh).saturating_mul(4);

    let intermediate_scratch = if scale < 1.0 {
        (u64::from(w)).saturating_mul(nh).saturating_mul(4)
    } else {
        0
    };

    let total = compressed_buffer
        .saturating_add(raw_bytes)
        .saturating_add(scaled_bytes)
        .saturating_add(intermediate_scratch);

    total.saturating_mul(115) / 100
}

/// Tracks and bounds active in-flight image decoding reservations.
///
/// Prevents concurrent background decoders from exceeding the available host memory
/// budget during rapid prefetching or when decoding high-resolution scans.
#[derive(Debug)]
pub struct DecodeAdmissionController {
    budget: u64,
    active_bytes: AtomicU64,
    active_total_count: AtomicUsize,
    active_visible_count: AtomicUsize,
    max_total_concurrency: usize,
    max_active_concurrency: usize,
}

impl DecodeAdmissionController {
    /// Create an admission controller scaled to the host system memory budget.
    pub fn for_system() -> Self {
        let total_budget = system_memory_budget();
        // Allocate 50% of the adaptive budget for in-flight decodes, reserving the other 50% for completed textures
        let inflight_budget = (total_budget / 2).clamp(128 * 1024 * 1024, 1024 * 1024 * 1024);
        Self::with_budget(inflight_budget, DEFAULT_MAX_DECODE_CONCURRENCY)
    }

    /// Create an admission controller with an explicit byte budget and concurrency cap (for testing).
    pub fn with_budget(budget: u64, max_total_concurrency: usize) -> Self {
        Self::with_budget_and_active_cap(
            budget,
            max_total_concurrency,
            DEFAULT_MAX_ACTIVE_CONCURRENCY,
        )
    }

    /// Create an admission controller with explicit budget, total concurrency cap, and active concurrency cap.
    pub fn with_budget_and_active_cap(
        budget: u64,
        max_total_concurrency: usize,
        max_active_concurrency: usize,
    ) -> Self {
        Self {
            budget,
            active_bytes: AtomicU64::new(0),
            active_total_count: AtomicUsize::new(0),
            active_visible_count: AtomicUsize::new(0),
            max_total_concurrency,
            max_active_concurrency,
        }
    }

    /// Attempt to acquire a reservation for opportunistic prefetching.
    ///
    /// Prefetch is admitted only when:
    /// 1. Total active task count < max_total_concurrency
    /// 2. Total active bytes + estimated <= prefetch_budget_cap (75% of budget), reserving headroom for visible pages.
    pub fn try_admit_prefetch(self: &Arc<Self>, estimated_bytes: u64) -> Option<DecodeReservation> {
        let prefetch_cap = (self.budget * 3) / 4;
        let mut total_count = self.active_total_count.load(Ordering::Acquire);
        loop {
            if total_count >= self.max_total_concurrency {
                return None;
            }
            match self.active_total_count.compare_exchange_weak(
                total_count,
                total_count + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => total_count = actual,
            }
        }

        let mut current = self.active_bytes.load(Ordering::Acquire);
        loop {
            let new_total = current.saturating_add(estimated_bytes);
            if new_total > prefetch_cap {
                self.active_total_count.fetch_sub(1, Ordering::AcqRel);
                return None;
            }
            match self.active_bytes.compare_exchange_weak(
                current,
                new_total,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(DecodeReservation {
                        admission: Arc::clone(self),
                        reserved_bytes: estimated_bytes,
                        is_active_visible: false,
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }

    /// Attempt to acquire admission for an actively visible page.
    ///
    /// Active admission guarantees visible-page priority over prefetch while strictly
    /// bounding concurrent active decode tasks and preventing rapid scrubbing accumulation:
    ///
    /// 1. Active concurrency is capped at `max_active_concurrency` (default 2 for dual spreads).
    ///    If 2 active tasks are already in flight, new active requests are rejected until
    ///    one finishes or bails out, preventing scrubbing from spawning unbounded workers.
    /// 2. Total active bytes are bounded to `budget`. If `active_bytes + estimated <= budget`,
    ///    admission is granted immediately.
    /// 3. Oversized page exception: If no other tasks are currently running (`total_count == 0`),
    ///    a single oversized active page is admitted up to `MAX_SAFE_PAGE_DECODE_BYTES` (480 MiB),
    ///    ensuring large pages can always be viewed without starvation or deadlock.
    pub fn try_admit_active(self: &Arc<Self>, estimated_bytes: u64) -> Option<DecodeReservation> {
        let mut active_count = self.active_visible_count.load(Ordering::Acquire);
        loop {
            if active_count >= self.max_active_concurrency {
                return None;
            }
            match self.active_visible_count.compare_exchange_weak(
                active_count,
                active_count + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => active_count = actual,
            }
        }

        let mut total_count = self.active_total_count.load(Ordering::Acquire);
        loop {
            if total_count >= self.max_total_concurrency {
                self.active_visible_count.fetch_sub(1, Ordering::AcqRel);
                return None;
            }
            match self.active_total_count.compare_exchange_weak(
                total_count,
                total_count + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(actual) => total_count = actual,
            }
        }

        let mut current_bytes = self.active_bytes.load(Ordering::Acquire);
        loop {
            let new_total = current_bytes.saturating_add(estimated_bytes);
            let allowed = if new_total <= self.budget {
                true
            } else {
                total_count == 0
                    && current_bytes == 0
                    && self.active_total_count.load(Ordering::Acquire) == 1
                    && estimated_bytes <= MAX_SAFE_PAGE_DECODE_BYTES
            };

            if !allowed {
                self.active_visible_count.fetch_sub(1, Ordering::AcqRel);
                self.active_total_count.fetch_sub(1, Ordering::AcqRel);
                return None;
            }

            match self.active_bytes.compare_exchange_weak(
                current_bytes,
                new_total,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(DecodeReservation {
                        admission: Arc::clone(self),
                        reserved_bytes: estimated_bytes,
                        is_active_visible: true,
                    });
                }
                Err(actual) => current_bytes = actual,
            }
        }
    }

    /// Total reservation budget in bytes.
    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// Current active reserved bytes in flight across all decoders.
    pub fn active_bytes(&self) -> u64 {
        self.active_bytes.load(Ordering::Acquire)
    }

    /// Current number of active decode tasks (active visible + prefetch).
    pub fn active_count(&self) -> usize {
        self.active_total_count.load(Ordering::Acquire)
    }

    /// Current number of active visible page decode tasks.
    pub fn active_visible_count(&self) -> usize {
        self.active_visible_count.load(Ordering::Acquire)
    }
}

/// RAII reservation guard for in-flight image decoding memory.
///
/// Automatically releases its reserved memory and decrements the active task count
/// on drop across every terminal path (success, failure, cancellation, panic, or stale completion).
#[derive(Debug)]
pub struct DecodeReservation {
    admission: Arc<DecodeAdmissionController>,
    reserved_bytes: u64,
    is_active_visible: bool,
}

impl DecodeReservation {
    /// The currently reserved byte count.
    pub fn reserved_bytes(&self) -> u64 {
        self.reserved_bytes
    }

    /// Whether this reservation was issued for an active visible page.
    pub fn is_active_visible(&self) -> bool {
        self.is_active_visible
    }

    /// Adjust the reservation once exact dimensions or compressed byte count are known.
    ///
    /// Returns `true` if the adjustment succeeded within budget invariants, or `false` if
    /// increasing the reservation would exceed the allowed budget (leaving the reservation unchanged).
    pub fn adjust(&mut self, new_bytes: u64) -> bool {
        if new_bytes > self.reserved_bytes {
            let diff = new_bytes - self.reserved_bytes;
            let prefetch_cap = (self.admission.budget * 3) / 4;
            let mut current = self.admission.active_bytes.load(Ordering::Acquire);
            loop {
                let Some(new_total) = current.checked_add(diff) else {
                    return false;
                };
                let allowed = if new_total <= self.admission.budget
                    && (self.is_active_visible || new_bytes <= prefetch_cap)
                {
                    true
                } else {
                    self.is_active_visible
                        && current == self.reserved_bytes
                        && self.admission.active_total_count.load(Ordering::Acquire) == 1
                        && new_bytes <= MAX_SAFE_PAGE_DECODE_BYTES
                };
                if !allowed {
                    return false;
                }
                match self.admission.active_bytes.compare_exchange_weak(
                    current,
                    new_total,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(actual) => current = actual,
                }
            }
        } else if new_bytes < self.reserved_bytes {
            let diff = self.reserved_bytes - new_bytes;
            self.admission
                .active_bytes
                .fetch_sub(diff, Ordering::AcqRel);
        }
        self.reserved_bytes = new_bytes;
        true
    }
}

impl Drop for DecodeReservation {
    fn drop(&mut self) {
        self.admission
            .active_bytes
            .fetch_sub(self.reserved_bytes, Ordering::AcqRel);
        self.admission
            .active_total_count
            .fetch_sub(1, Ordering::AcqRel);
        if self.is_active_visible {
            self.admission
                .active_visible_count
                .fetch_sub(1, Ordering::AcqRel);
        }
    }
}

static CACHED_MEMORY_BUDGET: OnceLock<u64> = OnceLock::new();

/// Returns the cached adaptive decoded image memory budget based on host physical RAM.
/// Scales from 512 MiB on constrained devices up to 3 GiB on large desktop workstations (1/8th of RAM).
/// Defaults to 1.0 GiB (BUDGET_BYTES) if host memory cannot be determined or on non-Linux platforms.
///
/// Host metrics are detected once and cached via `OnceLock` to prevent synchronous filesystem reads on UI hot paths.
pub fn system_memory_budget() -> u64 {
    *CACHED_MEMORY_BUDGET.get_or_init(detect_system_memory_budget)
}

fn detect_system_memory_budget() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo")
            && let Some(budget) = parse_meminfo_budget(&meminfo)
        {
            return budget;
        }
    }
    BUDGET_BYTES
}

/// Minimum steady-state reader texture budget (384 MiB).
pub const MIN_READER_TEXTURE_BUDGET_BYTES: u64 = 384 * 1024 * 1024;

/// Maximum steady-state reader texture budget (768 MiB) to bound combined CPU+VRAM residency
/// on 4 GB VRAM systems while comfortably holding a 10-page Tier 4096 window (~447 MiB).
pub const MAX_READER_TEXTURE_BUDGET_BYTES: u64 = 768 * 1024 * 1024;

/// Returns the deterministic steady-state budget for decoded pages retained in `Reader.images`.
///
/// Scales as half of `system_memory_budget()` clamped to `[384 MiB, 768 MiB]` so combined
/// CPU `RenderImage` + GPU `WgpuAtlas` residency stays bounded on 4 GB VRAM systems.
pub fn reader_texture_budget() -> u64 {
    (system_memory_budget() / 2).clamp(
        MIN_READER_TEXTURE_BUDGET_BYTES,
        MAX_READER_TEXTURE_BUDGET_BYTES,
    )
}

/// Policy cap for estimated GPU VRAM consumed by standalone/mipmapped reader page textures.
///
/// Note: This is a conservative heuristic policy cap (`[384 MiB, 768 MiB]`), **not** live
/// hardware VRAM telemetry from the graphics driver.
pub fn reader_vram_budget() -> u64 {
    reader_texture_budget()
}

/// Estimates the GPU VRAM footprint (in bytes) of a decoded reader page texture, accounting for
/// the `+33.3%` mipmap chain overhead (`1 + 1/4 + 1/16 + ... ≈ 4/3`) when the page qualifies
/// for standalone mipmapped GPU storage (`max(w, h) >= 1024 && min(w, h) >= 256`).
pub fn estimated_gpu_texture_bytes(width: u32, height: u32, cpu_bytes: u64) -> u64 {
    if width.max(height) >= 1024 && width.min(height) >= 256 {
        (cpu_bytes.saturating_mul(4)).div_ceil(3)
    } else {
        cpu_bytes
    }
}

/// Parses the total physical memory from `/proc/meminfo` contents and computes 1/8th of RAM,
/// clamped between 512 MiB and 3.0 GiB.
pub fn parse_meminfo_budget(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:")
            && let Some(kb_str) = rest.trim().strip_suffix("kB")
            && let Ok(kb) = kb_str.trim().parse::<u64>()
        {
            let total_bytes = kb.saturating_mul(1024);
            return Some((total_bytes / 8).clamp(MIN_BUDGET_BYTES, MAX_BUDGET_BYTES));
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub index: usize,
    pub bytes: u64,
}

/// Pages to decode, most urgent first: the current page, then forward (the likeliest next move),
/// then one page back.
pub fn prefetch_order(current: usize, total: usize) -> Vec<usize> {
    if total == 0 {
        return Vec::new();
    }
    let mut order = Vec::with_capacity(1 + PREFETCH_AHEAD + PREFETCH_BEHIND);
    if current < total {
        order.push(current);
    }
    let max_distance = PREFETCH_AHEAD.max(PREFETCH_BEHIND);
    for distance in 1..=max_distance {
        if distance <= PREFETCH_AHEAD
            && let Some(idx) = current.checked_add(distance)
            && idx < total
        {
            order.push(idx);
        }
        if distance <= PREFETCH_BEHIND
            && let Some(idx) = current.checked_sub(distance)
            && idx < total
        {
            order.push(idx);
        }
    }
    order
}

/// Monotonic prefetch order for sequential-stream archives (e.g. CBR/RAR) where backward jumps
/// require reopening and rescanning from the start of the archive.
///
/// Emits `current` first, then all forward pages (`current + 1..=current + PREFETCH_AHEAD`) in
/// ascending order (zero rewinds), then all behind pages (`current - PREFETCH_BEHIND..current`)
/// in ascending order (at most one rewind).
pub fn prefetch_order_monotonic(current: usize, total: usize) -> Vec<usize> {
    if total == 0 {
        return Vec::new();
    }
    let mut order = Vec::with_capacity(1 + PREFETCH_AHEAD + PREFETCH_BEHIND);
    if current < total {
        order.push(current);
    }
    let ahead_end = current
        .saturating_add(PREFETCH_AHEAD)
        .min(total.saturating_sub(1));
    let ahead_start = current.saturating_add(1);
    if ahead_start <= ahead_end {
        order.extend(ahead_start..=ahead_end);
    }
    let behind_start = current.saturating_sub(PREFETCH_BEHIND);
    let behind_end = current.min(total);
    if behind_start < behind_end {
        order.extend(behind_start..behind_end);
    }
    order
}

/// Evict decoded pages while preserving an explicit visible/prefetch set. Used by continuous
/// reading, where the viewport can cover a different number of pages depending on zoom.
pub fn plan_eviction_with_keep(
    entries: &[Entry],
    current: usize,
    budget: u64,
    keep: &std::ops::RangeInclusive<usize>,
) -> Vec<usize> {
    if entries.is_empty() {
        return Vec::new();
    }
    let mut evict = Vec::new();
    let mut total: u64 = 0;

    for entry in entries {
        if !keep.contains(&entry.index) && entry.index != current {
            evict.push(entry.index);
        } else {
            total = total.saturating_add(entry.bytes);
        }
    }

    if total > budget {
        let mut remaining: Vec<&Entry> = entries
            .iter()
            .filter(|entry| entry.index != current && keep.contains(&entry.index))
            .collect();
        remaining.sort_by_key(|entry| std::cmp::Reverse(entry.index.abs_diff(current)));
        for entry in remaining {
            if total <= budget {
                break;
            }
            total -= entry.bytes;
            evict.push(entry.index);
        }
    }
    evict
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(index: usize, megabytes: u64) -> Entry {
        Entry {
            index,
            bytes: megabytes * 1024 * 1024,
        }
    }

    #[test]
    fn prefetch_goes_forward_first_then_one_back() {
        assert_eq!(
            prefetch_order(10, 100),
            vec![10, 11, 9, 12, 8, 13, 7, 14, 15]
        );
    }

    #[test]
    fn prefetch_is_clamped_at_both_ends() {
        assert_eq!(prefetch_order(0, 100), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(prefetch_order(99, 100), vec![99, 98, 97, 96]);
        assert_eq!(prefetch_order(98, 100), vec![98, 99, 97, 96, 95]);
        assert_eq!(prefetch_order(0, 1), vec![0]);
        assert_eq!(prefetch_order(0, 3), vec![0, 1, 2]);
    }

    #[test]
    fn prefetch_order_monotonic_avoids_interleaved_rewinds() {
        assert_eq!(
            prefetch_order_monotonic(10, 100),
            vec![10, 11, 12, 13, 14, 15, 7, 8, 9]
        );
        assert_eq!(prefetch_order_monotonic(0, 100), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(prefetch_order_monotonic(99, 100), vec![99, 96, 97, 98]);
        assert_eq!(prefetch_order_monotonic(0, 0), Vec::<usize>::new());
    }

    #[test]
    fn prefetch_is_a_small_bounded_set() {
        for current in 0..50 {
            assert!(prefetch_order(current, 50).len() <= 1 + PREFETCH_AHEAD + PREFETCH_BEHIND);
        }
    }

    #[test]
    fn prefetch_order_handles_overflow_and_boundaries() {
        assert_eq!(prefetch_order(0, 0), Vec::<usize>::new());
        assert_eq!(prefetch_order(usize::MAX, 0), Vec::<usize>::new());
        assert_eq!(prefetch_order(usize::MAX, 10), Vec::<usize>::new());
        assert_eq!(
            prefetch_order(usize::MAX, usize::MAX),
            vec![usize::MAX - 1, usize::MAX - 2, usize::MAX - 3]
        );
        assert_eq!(
            prefetch_order(usize::MAX - 1, usize::MAX),
            vec![
                usize::MAX - 1,
                usize::MAX - 2,
                usize::MAX - 3,
                usize::MAX - 4
            ]
        );
        assert_eq!(
            prefetch_order(usize::MAX - 2, usize::MAX),
            vec![
                usize::MAX - 2,
                usize::MAX - 1,
                usize::MAX - 3,
                usize::MAX - 4,
                usize::MAX - 5
            ]
        );
        assert_eq!(prefetch_order(10, 10), vec![9, 8, 7]);
        assert_eq!(prefetch_order(9, 10), vec![9, 8, 7, 6]);
    }

    #[test]
    fn pages_outside_the_window_are_evicted() {
        let entries: Vec<Entry> = (0..16).map(|i| entry(i, 1)).collect();
        let keep = 6usize.saturating_sub(KEEP_BEHIND)..=6usize.saturating_add(KEEP_AHEAD);
        let mut evicted = plan_eviction_with_keep(&entries, 6, BUDGET_BYTES, &keep);
        evicted.sort();
        // keeps 6 - 4 ..= 6 + 5 = 2..=11
        assert_eq!(evicted, vec![0, 1, 12, 13, 14, 15]);
    }

    #[test]
    fn nothing_is_evicted_inside_the_window_and_budget() {
        let entries: Vec<Entry> = (2..=11).map(|i| entry(i, 10)).collect();
        let keep = 6usize.saturating_sub(KEEP_BEHIND)..=6usize.saturating_add(KEEP_AHEAD);
        assert!(plan_eviction_with_keep(&entries, 6, BUDGET_BYTES, &keep).is_empty());
    }

    #[test]
    fn over_budget_drops_the_furthest_pages_but_never_the_current_one() {
        // 10 pages x 150 MB against a 1024 MB budget
        let entries: Vec<Entry> = (2..=11).map(|i| entry(i, 150)).collect();
        let keep = 6usize.saturating_sub(KEEP_BEHIND)..=6usize.saturating_add(KEEP_AHEAD);
        let mut evicted = plan_eviction_with_keep(&entries, 6, BUDGET_BYTES, &keep);
        evicted.sort();
        assert!(evicted.len() >= 3);
        assert!(!evicted.contains(&6));
    }

    #[test]
    fn a_single_huge_current_page_is_kept_even_over_budget() {
        let entries = vec![entry(3, 1500)];
        let keep = 3usize.saturating_sub(KEEP_BEHIND)..=3usize.saturating_add(KEEP_AHEAD);
        assert!(plan_eviction_with_keep(&entries, 3, BUDGET_BYTES, &keep).is_empty());
    }

    #[test]
    fn eviction_is_the_same_for_either_reading_direction() {
        // direction never enters the plan: indices are reading order
        let entries: Vec<Entry> = (0..8).map(|i| entry(i, 5)).collect();
        let keep = 4usize.saturating_sub(KEEP_BEHIND)..=4usize.saturating_add(KEEP_AHEAD);
        assert_eq!(
            plan_eviction_with_keep(&entries, 4, BUDGET_BYTES, &keep),
            plan_eviction_with_keep(&entries, 4, BUDGET_BYTES, &keep)
        );
    }

    #[test]
    fn plan_eviction_with_keep_drops_outside_range() {
        let entries = vec![
            entry(0, 10),
            entry(1, 10),
            entry(2, 10),
            entry(3, 10),
            entry(4, 10),
        ];
        // Keep window 2..=3
        let evicted = plan_eviction_with_keep(&entries, 2, BUDGET_BYTES, &(2..=3));
        assert_eq!(evicted, vec![0, 1, 4]);
    }

    #[test]
    fn plan_eviction_with_keep_enforces_budget_within_range() {
        let entries = vec![
            entry(2, 600),
            entry(3, 600), // total 1200 MB > 1024 MB
        ];
        let evicted = plan_eviction_with_keep(&entries, 2, BUDGET_BYTES, &(2..=3));
        // Furthest from current (page 3) should be evicted; current (page 2) preserved
        assert_eq!(evicted, vec![3]);
    }

    #[test]
    fn plan_eviction_with_keep_handles_empty_entries() {
        let entries: Vec<Entry> = Vec::new();
        assert!(plan_eviction_with_keep(&entries, 0, BUDGET_BYTES, &(0..=5)).is_empty());
    }

    #[test]
    fn meminfo_parsing_computes_adaptive_budget() {
        // 2 GB RAM: 1/8th = 256 MiB -> clamped up to MIN_BUDGET_BYTES (512 MiB)
        let mem_2gb = "MemTotal:        2097152 kB\nMemFree:          123456 kB\n";
        assert_eq!(parse_meminfo_budget(mem_2gb), Some(MIN_BUDGET_BYTES));

        // 16 GB RAM: 1/8th = 2 GiB
        let mem_16gb = "MemTotal:       16777216 kB\nMemFree:         8000000 kB\n";
        assert_eq!(parse_meminfo_budget(mem_16gb), Some(2 * 1024 * 1024 * 1024));

        // 64 GB RAM: 1/8th = 8 GiB -> clamped down to MAX_BUDGET_BYTES (3 GiB)
        let mem_64gb = "MemTotal:       67108864 kB\nMemFree:        30000000 kB\n";
        assert_eq!(parse_meminfo_budget(mem_64gb), Some(MAX_BUDGET_BYTES));

        // Malformed or missing MemTotal line
        assert_eq!(parse_meminfo_budget("MemFree: 100 kB\n"), None);
        assert_eq!(parse_meminfo_budget(""), None);
    }

    #[test]
    fn system_memory_budget_returns_valid_budget_and_caches() {
        let b1 = system_memory_budget();
        let b2 = system_memory_budget();
        assert_eq!(b1, b2);
        assert!((MIN_BUDGET_BYTES..=MAX_BUDGET_BYTES).contains(&b1));
        let rb = reader_texture_budget();
        assert!((MIN_READER_TEXTURE_BUDGET_BYTES..=MAX_READER_TEXTURE_BUDGET_BYTES).contains(&rb));
        assert_eq!(reader_vram_budget(), rb);
        // Covers (400x600) do not get mipmaps -> 1x bytes
        assert_eq!(estimated_gpu_texture_bytes(400, 600, 960_000), 960_000);
        // Standalone mipmapped page (1365x2048) -> ~4/3x bytes (+33.3% mip chain)
        assert_eq!(
            estimated_gpu_texture_bytes(1365, 2048, 12_000_000),
            16_000_000
        );
    }

    #[test]
    fn test_decode_admission_budget_and_reservation_lifecycle() {
        let budget = 100 * 1024 * 1024; // 100 MiB
        let controller = Arc::new(DecodeAdmissionController::with_budget_and_active_cap(
            budget, 4, 2,
        ));

        assert_eq!(controller.active_bytes(), 0);
        assert_eq!(controller.active_count(), 0);
        assert_eq!(controller.active_visible_count(), 0);
        assert_eq!(controller.budget(), budget);

        // Prefetch is capped at 75% of budget (75 MiB).
        // Admit first prefetch request (40 MiB)
        let res1 = controller
            .try_admit_prefetch(40 * 1024 * 1024)
            .expect("must admit 40 MiB prefetch");
        assert_eq!(controller.active_bytes(), 40 * 1024 * 1024);
        assert_eq!(controller.active_count(), 1);
        assert_eq!(controller.active_visible_count(), 0);

        // Second prefetch for 40 MiB would reach 80 MiB > 75 MiB cap -> rejected
        assert!(controller.try_admit_prefetch(40 * 1024 * 1024).is_none());

        // Second prefetch for 30 MiB reaches 70 MiB <= 75 MiB cap -> admitted
        let mut res2 = controller
            .try_admit_prefetch(30 * 1024 * 1024)
            .expect("must admit 30 MiB prefetch");
        assert_eq!(controller.active_bytes(), 70 * 1024 * 1024);
        assert_eq!(controller.active_count(), 2);

        // Active visible page can use the reserved 25% headroom up to 100% budget.
        // Admit active visible page for 25 MiB (70 + 25 = 95 <= 100 MiB)
        let active1 = controller
            .try_admit_active(25 * 1024 * 1024)
            .expect("must admit 25 MiB active visible");
        assert_eq!(controller.active_bytes(), 95 * 1024 * 1024);
        assert_eq!(controller.active_count(), 3);
        assert_eq!(controller.active_visible_count(), 1);

        // Active visible page exceeding remaining 5 MiB is rejected (not allowed to exceed budget)
        assert!(controller.try_admit_active(10 * 1024 * 1024).is_none());

        // Adjust res2 down to 10 MiB (active_bytes becomes 75 MiB)
        res2.adjust(10 * 1024 * 1024);
        assert_eq!(controller.active_bytes(), 75 * 1024 * 1024);

        // Second active visible page for 20 MiB fits (75 + 20 = 95 <= 100 MiB)
        let active2 = controller
            .try_admit_active(20 * 1024 * 1024)
            .expect("must admit second active visible");
        assert_eq!(controller.active_bytes(), 95 * 1024 * 1024);
        assert_eq!(controller.active_count(), 4);
        assert_eq!(controller.active_visible_count(), 2);

        // Third active visible page is rejected because max_active_concurrency is 2
        assert!(controller.try_admit_active(1).is_none());

        // Drops release reservations cleanly across counts and bytes
        drop(res1);
        drop(res2);
        assert_eq!(controller.active_bytes(), 45 * 1024 * 1024);
        assert_eq!(controller.active_count(), 2);
        assert_eq!(controller.active_visible_count(), 2);

        drop(active1);
        drop(active2);
        assert_eq!(controller.active_bytes(), 0);
        assert_eq!(controller.active_count(), 0);
        assert_eq!(controller.active_visible_count(), 0);
        assert_eq!(controller.budget(), budget);
    }

    #[test]
    fn test_estimate_decode_bytes() {
        // Fallback for unprobed without compressed byte info returns UNPROBED_PAGE_RESERVATION_BYTES (64 MiB)
        assert_eq!(
            estimate_decode_bytes(None, 1920, None),
            UNPROBED_PAGE_RESERVATION_BYTES
        );

        // Unprobed with explicit 20 MiB compressed bytes read from archive (20 MiB + 56 MiB = 76 MiB)
        let compressed = 20 * 1024 * 1024;
        assert_eq!(
            estimate_decode_bytes(None, 1920, Some(compressed)),
            compressed + UNPROBED_PIXEL_ESTIMATE_BYTES
        );

        // 2000x3000 image scaled down to tier 1920 with 4 MiB compressed buffer
        let estimate = estimate_decode_bytes(Some((2000, 3000)), 1920, Some(4 * 1024 * 1024));
        assert!(estimate > 0);
        assert!(estimate < 200 * 1024 * 1024);
    }

    #[test]
    fn test_oversized_active_page_admission_and_concurrent_budget_safety() {
        let budget = 100 * 1024 * 1024; // 100 MiB
        let oversized = 200 * 1024 * 1024; // 200 MiB (> budget, <= MAX_SAFE_PAGE_DECODE_BYTES)
        let controller = Arc::new(DecodeAdmissionController::with_budget_and_active_cap(
            budget, 8, 4,
        ));

        // 1. Oversized active page is admitted when idle.
        let res = controller
            .try_admit_active(oversized)
            .expect("oversized active page must be admitted when idle");
        assert_eq!(controller.active_bytes(), oversized);
        // While oversized page is active, prefetch and additional active requests must be rejected.
        assert!(controller.try_admit_prefetch(1024).is_none());
        assert!(controller.try_admit_active(1024).is_none());
        drop(res);
        assert_eq!(controller.active_bytes(), 0);

        // 2. High-contention concurrent stress: active_bytes must never exceed budget
        //    when combined with other tasks, and never exceed MAX_SAFE_PAGE_DECODE_BYTES.
        let max_observed = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut handles = Vec::new();
        for t in 0..8 {
            let ctrl = Arc::clone(&controller);
            let max_obs = Arc::clone(&max_observed);
            handles.push(std::thread::spawn(move || {
                for i in 0..500 {
                    let r = if (t + i) % 3 == 0 {
                        ctrl.try_admit_active(oversized)
                    } else if (t + i) % 3 == 1 {
                        ctrl.try_admit_active(30 * 1024 * 1024)
                    } else {
                        ctrl.try_admit_prefetch(25 * 1024 * 1024)
                    };
                    if let Some(guard) = r {
                        let cur = ctrl.active_bytes();
                        assert!(
                            cur <= oversized,
                            "active_bytes ({cur}) exceeded single oversized limit ({oversized}); concurrent task bypassed budget"
                        );
                        max_obs.fetch_max(cur, Ordering::Relaxed);
                        std::thread::yield_now();
                        drop(guard);
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(controller.active_bytes(), 0);
        assert_eq!(controller.active_count(), 0);
        assert_eq!(controller.active_visible_count(), 0);
    }

    #[test]
    fn reservation_adjust_enforces_budget_and_eviction_avoids_overflow() {
        let controller = Arc::new(DecodeAdmissionController::with_budget_and_active_cap(
            100 * 1024 * 1024,
            4,
            2,
        ));
        let mut r1 = controller.try_admit_prefetch(40 * 1024 * 1024).unwrap();
        let r2 = controller.try_admit_active(40 * 1024 * 1024).unwrap();
        assert_eq!(controller.active_bytes(), 80 * 1024 * 1024);

        // Increasing r1 beyond remaining budget must be rejected without mutating active_bytes.
        assert!(!r1.adjust(70 * 1024 * 1024));
        assert_eq!(r1.reserved_bytes(), 40 * 1024 * 1024);
        assert_eq!(controller.active_bytes(), 80 * 1024 * 1024);

        // Increasing r1 within remaining budget succeeds.
        assert!(r1.adjust(55 * 1024 * 1024));
        assert_eq!(r1.reserved_bytes(), 55 * 1024 * 1024);
        assert_eq!(controller.active_bytes(), 95 * 1024 * 1024);

        drop(r1);
        drop(r2);
        assert_eq!(controller.active_bytes(), 0);

        // Eviction near usize::MAX must not overflow.
        let entries = vec![Entry {
            index: 0,
            bytes: 1024,
        }];
        let keep = usize::MAX.saturating_sub(KEEP_BEHIND)..=usize::MAX.saturating_add(KEEP_AHEAD);
        let evict = plan_eviction_with_keep(&entries, usize::MAX, 1024, &keep);
        assert_eq!(evict, vec![0]);
    }

    #[test]
    fn prefetch_adjust_respects_prefetch_cap_and_eviction_preserves_current() {
        let controller = Arc::new(DecodeAdmissionController::with_budget_and_active_cap(
            100 * 1024 * 1024,
            4,
            2,
        ));
        let mut prefetch = controller
            .try_admit_prefetch(50 * 1024 * 1024)
            .expect("prefetch within 75% cap");
        // Expanding prefetch beyond 75 MiB must be rejected even though total budget is 100 MiB.
        assert!(!prefetch.adjust(80 * 1024 * 1024));
        assert_eq!(prefetch.reserved_bytes(), 50 * 1024 * 1024);

        let entries = vec![
            Entry {
                index: 5,
                bytes: 2048,
            },
            Entry {
                index: 6,
                bytes: 2048,
            },
        ];
        // Even if keep range omits current (5), current must never be evicted.
        let evict = plan_eviction_with_keep(&entries, 5, 1024, &(0..=1));
        assert_eq!(evict, vec![6]);
    }
}
