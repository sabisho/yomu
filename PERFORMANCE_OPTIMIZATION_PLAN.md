# Yomu — Performance Optimization Master Plan

**Date:** 2026-11-30  
**Target:** Safe Rust 2024 (`#![forbid(unsafe_code)]`), GPUI Kit `0.11.0` (`gpui-fast 0.1.19`), Linux/Wayland-first with macOS/Windows compatibility preserved.

---

## Phase 1: CBR/RAR Probing & Prefetch Ordering (Critical Impact)

**Goal:** Eliminate full-image decompression during CBR dimension probing and eliminate repeated `RarSession` archive re-opens during interleaved prefetching.

1. **Scoped / Lazy CBR Dimension Probing (`src/archive.rs::probe_pages_dimensions`, `src/app/reader_controller.rs`):**
   - Stop calling `header.read_bounded(MAX_PAGE_BYTES)` on every page of a RAR archive during `open_book`.
   - Probe only a small priority window around the opening page (using `read_prefix(64 * 1024)` for targeted pages) and populate `Book::page_dimensions` lazily as `RarSession` decodes pages during reading.
   - *Expected Impact:* Eliminates up to ~95%+ of background decompression CPU/RAM spike when opening unprobed CBR archives.

2. **Monotonic RAR Prefetch Ordering (`src/pagecache.rs`, `src/app/reader_controller.rs::sync_reader`, `src/archive.rs::rar_worker_loop`):**
   - Keep `current` page first, then order backward prefetch pages (`current-1`, `current-2`, `current-3`) in ascending physical order (`current-3 -> current-2 -> current-1`) in a single rewind pass before advancing forward (`current+1..current+5`), or reorder queued `RarTask`s in `rar_worker_loop` by physical index.
   - *Expected Impact:* Reduces RAR archive re-opens from 3+ per page turn to at most 1.

3. **Eliminate Redundant `detect_archive_format` Call (`src/app/reader_controller.rs::open_book`):**
   - Return `(Vec<String>, ArchiveFormat)` or detect format once before calling `list_pages` and `RarSession::open`.

---

## Phase 2: Image Decoding & Scaling Pipeline (High Impact)

**Goal:** Speed up grayscale manga JPEG and non-JPEG (PNG/WebP/GIF) decoding while reducing peak intermediate RAM.

1. **Single-Pass Grayscale JPEG Header & Vectorized Luma-to-BGRA (`src/imaging.rs::decode_jpeg_fit_bgra`):**
   - Avoid constructing a second `JpegDecoder` for `ColorSpace::Luma` when `components == 1` can be configured or decoded directly after a single header read.
   - Replace `for &y in &luma { bgra.extend_from_slice(&[y, y, y, 255]); }` with pre-sized `vec![0u8; total * 4]` + `as_chunks_mut::<4>()` (matching Phase 6's `rgb_to_bgra` optimization).

2. **Native-Channel Resizing Before BGRA Expansion (`src/imaging.rs::decode_fit_bgra`):**
   - For PNG/WebP/GIF `DynamicImage`, resize `ImageLuma8` (`PixelType::U8`) and `ImageRgb8` (`PixelType::U8x3`) *before* expanding to 4-channel BGRA, rather than calling `img.into_rgba8()` before `resize_rgba`.
   - *Expected Impact:* Up to 4x less resize compute/memory for 8-bit grayscale PNGs and 1.33x less for RGB PNGs.

3. **Filter & Tier Trade-off Evaluation (`src/imaging.rs`, `src/layout.rs`):**
   - Benchmark `ResizeFilter::Mitchell` / `Hamming` / `Triangle` against `CatmullRom` using `test_manga_screentone_and_line_art_psnr_metrics` to determine if faster convolution kernels preserve screentone fidelity.
   - Evaluate skipping CPU resize when `scale >= 0.85` (letting GPU bilinear handle minor downscales, since `tier 6144` unscaled at `158 ms` is faster than `tier 2048` at `192 ms`).

---

## Phase 3: Bulk Import Parallelism & Cover Cache I/O (High Impact)

**Goal:** Eliminate `fsync()` storms and single-threaded bottlenecks during bulk library imports.

1. **Non-Fsyncing Atomic Cover Writes (`src/library.rs::write_bytes_atomically` / `build_book`):**
   - Introduce `write_cache_bytes_atomically` (temp file + atomic rename, omitting `f.sync_all()` and `dir_file.sync_all()`) for regenerable JPEG cover thumbnails, retaining full `sync_all()` durability strictly for `library.json` and `progress.json`.
   - *Expected Impact:* Eliminates 2,000 `fsync()` barriers per 1,000-book import.

2. **Bounded Parallel Cover Generation (`src/library.rs::import_paths_with_progress_cancellable`):**
   - Process `Candidate`s across a bounded worker pool (e.g., `available_parallelism().min(4)`) using `std::thread::scope`, preserving cooperative cancellation (`AtomicBool`) and `remove_book_covers` cleanup.
   - *Expected Impact:* ~3–4x faster bulk import wall-clock time.

3. **Event-Driven Import Channel Consumption (`src/app/import.rs`):**
   - Replace the 16 ms `try_recv()` polling loop with a blocking/async wakeup or longer backoff when idle, reducing UI-executor wakeups during slow archive reads.

---

## Phase 4: Memory & Cache Tightening + Idle Polish (Medium Impact)

**Goal:** Lower steady-state RAM/VRAM ceilings and eliminate unnecessary per-frame and idle wakeups.

1. **Byte-Aware `BoundedCoverCache` (`src/ui/cover_cache.rs`):**
   - Bound cover cache by estimated decoded byte budget (e.g., `96 MiB` or `128` entries) instead of a flat `256` entry count (~240 MiB CPU + ~240 MiB VRAM worst-case).

2. **`ARCHIVE_POOL` Multi-Handle Support (`src/archive.rs::checkout_archive`):**
   - Allow pooling up to 2–4 `ZipArchive` handles for the same active path so concurrent background decode threads do not re-parse the ZIP central directory 7 times on initial book open.

3. **`sync_reader` & `plan_eviction_with_keep` Fast Paths (`src/app/reader_controller.rs`, `src/pagecache.rs`):**
   - Skip `cancellations.retain` when `cancellations.is_empty()` and avoid `wanted_scratch` re-dispatch on unchanged frames unless `page_decoded` freed admission slots.
   - Early-return empty `Vec::new()` in `plan_eviction_with_keep` without heap allocation when `total <= budget` and all entries are within `keep`.

4. **Reduce Idle Theme Watcher Frequency (`src/app/state.rs::watch_custom_theme_file`):**
   - Increase poll interval to 5–10 s (or backoff when unchanged) to cut idle voluntary context switches (~1.2/s -> <0.3/s) without adding external watcher dependencies.

5. **Fix Broken Benchmark Test (`src/tests.rs::perf_stage6b_persistence_baseline`):**
   - Update benchmark setup to satisfy `Library::save`'s `verified_on_disk` invariant so all 18 `perf_` benchmarks pass cleanly.

---

## Phase 5: Validation & Verification Gate

After each phase, execute inside `devenv shell`:
1. `cargo fmt --all -- --check`
2. `cargo check --all-targets`
3. `cargo clippy --all-targets --all-features -- -D warnings`
4. `cargo test --all-targets`
5. `cargo test --release perf_ -- --ignored --nocapture` (with `--test-threads=1` for RSS checks)
6. Live Wayland idle & reader smoke test (`./target/release/yomu`) measuring `VmRSS`, `VmHWM`, idle CPU, and voluntary context switches.

---

## Implementation Status Summary (2026-11-30)

- **Phase 1 (Complete):** Implemented `list_pages_with_format` (eliminating double format detection), scoped RAR/CBR dimension probing (`page.saturating_sub(4)..=(page + 12)` in `reader_controller.rs`), and `prefetch_order_monotonic` / monotonic spread prefetch ordering.
- **Phase 2 (Complete):** Implemented single-pass luma JPEG header/decode via `JpegDecoder::set_options`, vectorized `luma_to_bgra` and `rgb_to_bgra` (`as_chunks_mut::<4>()`), and native-channel `ImageLuma8`/`ImageRgb8` resizing before BGRA expansion; retained `CatmullRom` to preserve `PSNR > 40 dB` screentone quality.
- **Phase 3 (Complete):** Implemented `write_cache_bytes_atomically` (omitting `fsync` on regenerable cover thumbnails while keeping `sync_all()` on `library.json`/`progress.json`), bounded `<= 4`-worker parallel bulk import (`import_paths_with_progress_cancellable`), and adaptive `4–50 ms` channel backoff in `src/app/import.rs`.
- **Phase 4 (Complete):** Added byte-aware `BoundedCoverCache` (`128` entries / `96 MiB` cap), multi-handle `ARCHIVE_POOL` (up to `4` handles/path), `sync_reader` & `plan_eviction_with_keep` fast paths, `5000 ms` theme-watcher interval (`-60%` idle context switches), and fixed `perf_stage6b_persistence_baseline` (`18/18` release benchmarks passing).
- **Phase E (Final Audit Complete, 2026-12-01):** Established final baseline (`513` active tests, `19/19` release benchmarks, `169.5 MiB` Wayland idle RSS). See [FINAL_PERFORMANCE_AUDIT_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_PERFORMANCE_AUDIT_REPORT.md) and [FINAL_OPTIMIZATION_RECOMMENDATIONS.md](file:///home/sabisho/Projects/yomu/FINAL_OPTIMIZATION_RECOMMENDATIONS.md).
- **Phase F (Cold Page Evaluation Complete, 2026-12-01):** Benchmarked `2400×3600 -> Tier 2048` across all formats (`33.66 ms` PNG Luma, `43.16 ms` JPEG Luma, `82.03 ms` JPEG Color); confirmed `zune-jpeg 0.5.15` lacks scaled IDCT and rejected removing `CatmullRom` (`3.1×` RAM/VRAM penalty for `~17 ms` net gain) or downgrading to `Bilinear`/`Box` (`5–7 ms` gain). See [PHASE_F_IMPLEMENTATION_REPORT.md](file:///home/sabisho/Projects/yomu/PHASE_F_IMPLEMENTATION_REPORT.md).
