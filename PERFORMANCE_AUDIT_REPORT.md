# Yomu — Complete Performance Audit Report

**Date:** 2026-11-30  
**Scope:** Full-repository read-only performance audit across CPU, RAM, GPU/rendering, image decoding, archive I/O, UI/GPUI, startup, and idle behavior.  
**Toolchain & Runtime:** `rustc 1.99.0`, Rust 2024, `gpui-kit = 0.11.0` (`gpui-fast = 0.1.19`, `gpui-fast-wgpu = 0.1.19`, `wgpu = 30.0.1`), `tikv-jemallocator = 0.7.0`, `#![forbid(unsafe_code)]`.

---

## 1. Executive Summary & Overall Assessment

Yomu has already undergone substantial performance engineering across prior phases (jemalloc integration on Linux GNU, `LibraryRowCache` + `v_virtual_list` row virtualization, `ProgressStore` sidecar decoupling, `RarSession` worker confinement, `ContinuousLayoutCache` prefix sums, and `OnceLock` `/proc/meminfo` caching). As a result, **steady-state UI scrolling, continuous layout math, progress persistence, and idle CPU consumption are already strong**:

- **Live Wayland idle:** `0.000%` CPU (`0` utime/stime ticks over 8 s), `174,080 kB` (`170.0 MiB`) `VmRSS`, `24` threads, `1.2/sec` voluntary context switches.
- **10,000-book virtual grid scroll:** `0.002 ms` per cached frame (within a `6.94 ms` 144 Hz budget).
- **10,000-page continuous layout math:** `101.7 ns` settle/binary search + `9.5 ns` cached page counter.
- **Progress persistence (10,000 books):** `10.17 µs` serialization, `1.06 KB` payload, `0` bytes written to `library.json`.

However, **significant bottlenecks remain in four primary areas**:
1. **CBR/RAR dimension probing and backward prefetching:** `probe_pages_dimensions` decompresses entire images for all pages except the last (`src/archive.rs`), and `prefetch_order` interleaving forces `RarSession` to repeatedly close, reopen, and rescan from page 0.
2. **Image decoding & CPU vs. GPU scaling:** Decoding + CPU `CatmullRom` resizing of a single `3000x4500` JPEG takes `177–217 ms` (`158 ms` unscaled), grayscale manga JPEGs parse headers twice and expand luma pixels with per-pixel `extend_from_slice`, and non-JPEG formats convert to 4-channel RGBA8 *before* resizing.
3. **Dual CPU + GPU texture memory residency:** `gpui_fast::RenderImage` retains full uncompressed BGRA buffers in CPU RAM for the entire texture lifetime *in addition* to GPU `WgpuAtlas` VRAM copies, while `BoundedCoverCache` bounds by entry count (256) rather than bytes.
4. **Bulk import throughput & fsync storms:** `import_paths_with_progress_cancellable` processes books sequentially on 1 thread and executes 2 `fsync()` barriers (`f.sync_all()` + `dir_file.sync_all()`) per cover thumbnail.

---

## 2. Architecture & Rendering Pipeline Reality Check

### 2.1 What Executes on CPU vs. GPU
Inspection of `gpui-fast-0.1.19` and `gpui-fast-wgpu-0.1.19` (`wgpu 30.0.1`) confirms:
- **GPU-accelerated (`wgpu` / Vulkan on Linux Wayland):**
  - Quad vertex/fragment rasterization, alpha blending, rounded clipping, text glyph atlas compositing, and `FilterMode::Linear` bilinear texture sampling (`wgpu_renderer.rs:1205-1206`).
- **CPU-executed (Yomu background threads + GPUI):**
  - Archive decompression (`zip`, `unrar`), image decoding (`zune-jpeg`, `image`), SIMD downscaling (`fast_image_resize` `CatmullRom`), BGRA swizzling, and UI layout/element tree construction (`gpui-fast`).
  - **Why Yomu scales on CPU:** `WgpuAtlasTextures::push_texture` (`wgpu_atlas.rs:216`) creates atlas textures with `mip_level_count: 1` and samples them with `FilterMode::Linear`. Downscaling a `3000x4500` manga scan on the GPU without mipmaps produces severe screentone aliasing/moiré. CPU pre-scaling to fixed tiers (`TIERS = [1024, 1536, 2048, 3072, 4096, 6144]`) is an intentional quality trade-off, not an accidental software fallback.
- **Hybrid GPU observation:** On the test laptop (Intel i5-10300H + NVIDIA GTX 1650), `nvidia-smi pmon` showed only the Wayland compositor (`umbriel`) on the NVIDIA GPU while `yomu` ran idle at `174 MB` RSS, indicating `wgpu` selected the integrated GPU or did not allocate discrete GPU compute/graphics contexts at idle.

---

## 3. Prioritized Findings

### Finding F1 [Critical]: CBR/RAR Multi-Page Dimension Probing Decompresses Entire Images
- **Source:** [`src/archive.rs`](file:///home/sabisho/Projects/yomu/src/archive.rs#L898-L953) (`probe_pages_dimensions`)
- **Root Cause:** For RAR/CBR archives, `probe_pages_dimensions` only uses `header.read_prefix(64 * 1024)` when `target_map.len() == 1`. For all preceding entries, it calls `header.read_bounded(MAX_PAGE_BYTES as usize)` because `unrar::OpenArchive::read_prefix` (`vendor/unrar/src/open_archive.rs:414`) consumes `self` when aborting `RAR_TEST` via callback `-1`.
- **Evidence:** Direct code inspection of `src/archive.rs:928-945` and `vendor/unrar/src/open_archive.rs:396-439`.
- **Reproduction:** Open any multi-page `.cbr` archive without cached `Book::page_dimensions`. Every page except the last is decompressed 100% into RAM just to read its image header.
- **Proposed Solution:** Limit eager CBR probing to a small window around the opening page (e.g., `±8` pages) using `read_prefix(64 * 1024)` (reopening only for the small batch if needed) or populate `orig_sizes` lazily as pages are decoded by `RarSession`, rather than decompressing 200+ pages upfront.
- **Impact:** CPU: eliminates up to ~95%+ of decompression work on CBR open. RAM: eliminates transient full-archive decompression buffers. Responsiveness: prevents background CPU saturation competing with page 0 decode.
- **Complexity:** Medium. **Risks:** Delayed `SpreadPlan` classification for far-away pages in dual-page CBR mode until visited/probed.

### Finding F2 [Critical]: `prefetch_order` Interleaving Causes Repeated CBR/RAR Archive Rewinds
- **Source:** [`src/pagecache.rs`](file:///home/sabisho/Projects/yomu/src/pagecache.rs#L441-L465) (`prefetch_order`), [`src/archive.rs`](file:///home/sabisho/Projects/yomu/src/archive.rs#L382-L538) (`rar_worker_loop`)
- **Root Cause:** `prefetch_order` emits `[current, current+1, current-1, current+2, current-2, current+3, current-3, current+4, current+5]`. In `rar_worker_loop`, `target_is_behind` triggers whenever `known_positions[target] < current_physical_index`, closing and reopening the RAR archive and scanning headers from index 0. Because backward pages (`-1`, `-2`, `-3`) are interleaved after forward pages (`+1`, `+2`, `+3`), opening or turning to a middle page triggers 3 full archive re-opens and linear header scans.
- **Evidence:** Direct trace of `prefetch_order` and `rar_worker_loop` lines 417–431.
- **Reproduction:** Open a 200-page `.cbr` at page 100 and observe `RarSession` rewind count.
- **Proposed Solution:** For `RarSession` (or when `kind == SourceKind::Archive` and format is RAR), either order prefetch requests monotonically after `current` is satisfied (e.g. decode `current`, then ascending `current-3..current-1` in one rewind pass, then `current+1..current+5` in one forward pass), or batch/reorder pending `RarTask`s in `rar_worker_loop` by physical index.
- **Impact:** CPU & Disk I/O: reduces archive re-opens from 3+ per turn to at most 1. Responsiveness: faster prefetch availability for backward/spread pages.
- **Complexity:** Low–Medium. **Risks:** Slightly changes arrival order of `current-1` vs `current+1` if backward pages are batched first; `current` must always remain first.

### Finding F3 [High]: CPU Resize Overhead & Suboptimal Grayscale / Non-JPEG Decode Paths
- **Source:** [`src/imaging.rs`](file:///home/sabisho/Projects/yomu/src/imaging.rs#L135-L255) (`decode_jpeg_fit_bgra`, `decode_fit_bgra`)
- **Root Cause:**
  1. `decode_jpeg_fit_bgra` creates a `ColorSpace::BGRA` decoder, parses headers, discovers `components == 1` (grayscale manga), and creates a *second* `ColorSpace::Luma` decoder.
  2. Luma-to-BGRA expansion (`imaging.rs:183-186`) uses `for &y in &luma { bgra.extend_from_slice(&[y, y, y, 255]); }`, performing per-pixel capacity checks and scalar copies (the same anti-pattern fixed in `rgb_to_bgra` in Phase 6).
  3. `decode_fit_bgra` (`imaging.rs:239-249`) converts PNG/WebP/GIF images to 4-channel RGBA8 (`img.into_rgba8()`) *before* `resize_rgba`, performing up to 4x (for Luma8) or 1.33x (for Rgb8) unnecessary resize math and buffer allocation.
  4. `CatmullRom` resizing on CPU takes `299 ms` for `3000x4500 -> 1365x2048` (`perf_decode_cost_per_tier`), making `tier 2048` (`192 ms`) slower than unscaled `tier 6144` (`158 ms`).
- **Evidence:** `perf_decode_cost_per_tier` release benchmark (`158 ms` unscaled vs `192–217 ms` scaled; `299 ms` CatmullRom vs `237 ms` Triangle).
- **Proposed Solution:**
  - Replace luma `extend_from_slice` with pre-allocated `bgra.as_chunks_mut::<4>()` (or `chunks_exact_mut(4)`).
  - Avoid double header decode for luma JPEGs (inspect `ColorSpace` after single header decode or reuse options).
  - In `decode_fit_bgra`, resize `DynamicImage::ImageLuma8` / `ImageRgb8` in native channel count *before* expanding to BGRA.
  - Evaluate `ResizeFilter::Mitchell` / `Triangle` vs `CatmullRom` or `zune-jpeg` IDCT 1/2 / 1/4 fast-scaling when `scale <= 0.5`.
- **Impact:** CPU: ~15–35% faster decode+resize on grayscale manga and PNGs. RAM: 50–75% lower peak resize scratch for Luma8 PNGs.
- **Complexity:** Low–Medium. **Risks:** Must preserve screentone/line-art PSNR (`test_manga_screentone_and_line_art_psnr_metrics`).

### Finding F4 [High]: Bulk Import Is Single-Threaded and Executes 2 `fsync()` Barriers Per Cover
- **Source:** [`src/library.rs`](file:///home/sabisho/Projects/yomu/src/library.rs#L1709-L1780) (`import_paths_with_progress_cancellable`), [`src/library.rs`](file:///home/sabisho/Projects/yomu/src/library.rs#L1170-L1239) (`write_bytes_atomically`), [`src/app/import.rs`](file:///home/sabisho/Projects/yomu/src/app/import.rs#L245-L371) (`import_paths`)
- **Root Cause:**
  1. `import_paths_with_progress_cancellable` processes every candidate sequentially on 1 background thread.
  2. `build_book` writes each cover via `write_bytes_atomically`, which calls `f.sync_all()` + `dir_file.sync_all()` (2 fsync barriers per book) for regenerable thumbnail JPEGs.
  3. `import_paths` UI consumer polls `mpsc::TryRecvError::Empty` with a `16 ms` timer loop.
- **Evidence:** Direct code inspection of `src/library.rs:1216-1236, 1743, 2011` and `src/app/import.rs:368-370`.
- **Proposed Solution:**
  - Add a non-fsyncing `write_cache_bytes_atomically` (temp file + atomic rename, no `sync_all`) for regenerable cover thumbnails while keeping `sync_all` strictly for `library.json` and `progress.json`.
  - Parallelize `build_book` across a bounded worker pool (e.g., `std::thread::available_parallelism().min(4)`) during bulk imports.
- **Impact:** Responsiveness & Disk I/O: 3–4x faster bulk import CPU throughput and elimination of 2,000+ fsync stalls per 1,000-book import.
- **Complexity:** Medium. **Risks:** Thread oversubscription if unbounded; cap worker count and preserve cancellation + `remove_book_covers` cleanup.

### Finding F5 [High]: Dual CPU + GPU Texture Residency & Entry-Count Cover Cache
- **Source:** [`gpui-fast-0.1.19/src/assets.rs`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/assets.rs#L43-L49) (`RenderImage`), [`src/ui/cover_cache.rs`](file:///home/sabisho/Projects/yomu/src/ui/cover_cache.rs#L16-L30) (`BoundedCoverCache`), [`src/pagecache.rs`](file:///home/sabisho/Projects/yomu/src/pagecache.rs#L20-L27)
- **Root Cause:** `RenderImage` keeps the full BGRA pixel buffer in CPU RAM even after `WgpuAtlas` uploads it to GPU VRAM. Meanwhile, `pagecache::system_memory_budget()` allows up to 1.93 GiB (on 16 GiB RAM) of `RenderImage`s (meaning up to ~1.93 GiB CPU + ~1.93 GiB VRAM), and `BoundedCoverCache` caps at 256 entries regardless of byte size (up to ~240 MiB CPU + ~240 MiB VRAM at 400×600).
- **Evidence:** Code inspection of `RenderImage`, `WgpuAtlasTextures::insert`, `BoundedCoverCache`, and `pagecache::parse_meminfo_budget`.
- **Proposed Solution:**
  - Tighten `pagecache` default/steady-state keep window and `BoundedCoverCache` byte-aware limit (e.g., 128 entries or ~96 MiB) since virtualized library grids only show ~35 cards.
  - Note: Dropping CPU backing inside `RenderImage` requires upstream `gpui-fast` support and cannot be done in Yomu without violating Rule 3 / no-fork constraints.
- **Impact:** RAM & VRAM: ~30–50% lower steady-state memory ceiling during library browsing and reading.
- **Complexity:** Low. **Risks:** Evicting covers too aggressively on rapid library scrolling could cause cover re-decode flicker; 128 entries is ~3.6x the visible 35-card viewport.

### Finding F6 [Medium]: `sync_reader` Per-Frame Scans & `plan_eviction_with_keep` Allocations
- **Source:** [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L1482-L1515), [`src/pagecache.rs`](file:///home/sabisho/Projects/yomu/src/pagecache.rs#L476-L508)
- **Root Cause:** Even when `reader.last_sync_key == Some(sync_key)`, `sync_reader` runs `reader.cancellations.retain(...)` (linear scan of `wanted_scratch` per cancellation) and loops over `wanted_scratch` calling `request_page` on every frame. Additionally, `plan_eviction_with_keep` always allocates `Vec::new()` even when nothing needs eviction.
- **Evidence:** Direct inspection of `reader_controller.rs:1485-1514` and `pagecache.rs:482-507`.
- **Proposed Solution:** Skip `cancellations.retain` and `wanted_scratch` dispatch when `last_sync_key` matched AND `cancellations.is_empty()` AND all `wanted_scratch` pages are already cached or failed (or only retry deferred pages when `decode_admission` capacity frees up). Fast-path `plan_eviction_with_keep` to avoid `Vec` allocation when all entries are in `keep` and `total <= budget`.
- **Impact:** CPU: eliminates redundant per-frame HashMap/HashSet lookups during page slide animations and continuous scrolling.
- **Complexity:** Low. **Risks:** Must still retry deferred `request_page` calls when `page_decoded` completes.

### Finding F7 [Medium]: `ARCHIVE_POOL` Single-Checkout Contention on Concurrent CBZ Decodes
- **Source:** [`src/archive.rs`](file:///home/sabisho/Projects/yomu/src/archive.rs#L135-L187) (`ARCHIVE_POOL`, `checkout_archive`)
- **Root Cause:** `checkout_archive` pops the `ZipArchive` from `ARCHIVE_POOL`. When `DecodeAdmissionController` spawns up to 8 concurrent decode tasks for the same CBZ, threads 2–8 miss the pool and each re-open and re-parse the ZIP central directory from disk.
- **Evidence:** Direct inspection of `src/archive.rs:141-187`.
- **Proposed Solution:** Pool `Vec<CachedArchive>` by path allowing multiple handles per path (e.g. up to 4 handles for the active book) or share parsed central directory metadata if `zip` permits, reducing redundant central directory parses on initial book open.
- **Impact:** CPU & I/O: eliminates 6–7 redundant ZIP central directory parses on book open.
- **Complexity:** Low. **Risks:** Slightly more open FDs (bounded by pool cap of 8).

### Finding F8 [Medium]: Periodic 1.5 s Idle Timer Wakeups in `watch_custom_theme_file`
- **Source:** [`src/app/state.rs`](file:///home/sabisho/Projects/yomu/src/app/state.rs#L811-L875)
- **Root Cause:** `watch_custom_theme_file` runs an infinite 1,500 ms timer loop that wakes the UI thread (`this.read_with`) and spawns a background `stat()` task every 1.5 s forever, even when the user never edits `themes.toml`.
- **Evidence:** Code inspection + live Wayland measurement showing `1.2/sec` voluntary context switches at idle (`task-120`).
- **Proposed Solution:** Increase interval when unchanged (e.g. 5–10 s or only while window is focused/active) or replace polling with OS file-watcher (`inotify` / `notify` if justified, though exponential/longer backoff adds zero dependencies).
- **Impact:** Idle wakeups: reduces background idle wakeups by ~70–85% with zero new dependencies.
- **Complexity:** Low. **Risks:** Slightly slower hot-reload latency for `themes.toml` if backoff is used.

### Finding F9 [Medium]: Broken Ignored Persistence Baseline Benchmark (`perf_stage6b_persistence_baseline`)
- **Source:** [`src/tests.rs`](file:///home/sabisho/Projects/yomu/src/tests.rs) (`perf_stage6b_persistence_baseline`, panic at line 9176)
- **Root Cause:** Phase 7's `verified_on_disk` guard in `Library::save` rejects overwriting a non-empty `library.json` from an unverified `Library` instance, causing `perf_stage6b_persistence_baseline` to panic on `.unwrap()`.
- **Evidence:** Observed failure during `cargo test --release perf_ -- --ignored --nocapture` (`task-100`).
- **Proposed Solution:** Update the benchmark test to load or initialize `verified_on_disk` properly (isolated test fix).
- **Complexity:** Low.

### Finding F10 [Low]: Minor Redundancies (`detect_archive_format`, `harvest_from_library`)
- **Source:** [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L82-L88), [`src/app/persistence.rs`](file:///home/sabisho/Projects/yomu/src/app/persistence.rs#L38,L226), [`src/progress.rs`](file:///home/sabisho/Projects/yomu/src/progress.rs#L176-L202)
- **Root Cause:**
  1. `open_book` calls `archive::list_pages` (which calls `detect_archive_format`) and then calls `detect_archive_format` a second time for RAR.
  2. `save_library` / `save_library_debounced` calls `progress.harvest_from_library(&self.library)`, which allocates a `HashSet<&str>` of all books and scans every book.
- **Impact:** Low (~microseconds to ~1 ms on 10,000 books).

---

## 4. Revalidation of Historical Findings

| Historical Claim | Current Status (2026-11-30) | Evidence |
|---|---|---|
| Cached 10k-book library scroll: ~0.010 ms | **Confirmed & Faster:** `0.002 ms` (`perf_stage7_animation_scrolling_rendering_breakdown`) | `task-100` |
| RAR session reuse (200 pages): 230.66 ms -> 6.79 ms | **Confirmed:** `6.794 ms` (`33.97 µs/page`, 1 open) | `task-100` |
| Progress persistence (10k books): 17.07 MB -> 1.06 KB | **Confirmed:** `1.06 KB` (`1087 bytes`), `10.17 µs` serialize | `task-100` |
| GPUI Fast idle CPU: 0% | **Confirmed:** `0.000%` CPU (`0` ticks over 8 s live Wayland) | `task-120` |
| RAR dimension probing decompresses entire images | **Confirmed STILL PRESENT:** `read_bounded(MAX_PAGE_BYTES)` used for all entries except last | `src/archive.rs:936` |
| Intermediate image buffers / Luma expansion | **Partially Remediated:** `rgb_to_bgra` fixed, but luma JPEG still uses `extend_from_slice` & PNG converts to RGBA8 before resize | `src/imaging.rs:184,239` |
