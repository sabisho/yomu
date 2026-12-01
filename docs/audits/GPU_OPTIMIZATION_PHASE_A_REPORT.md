# Yomu — GPU Optimization Phase A Implementation Report

**Date:** 2026-11-30  
**Scope:** Implementation and validation of Phase A GPU/image/memory optimizations using official GPUI / GPUI Kit `0.11.0` (`gpui-fast 0.1.19`) APIs without modifying vendor or GPUI/WGPU dependencies.

---

## 1. Phase 0 Audit Validation Findings

Before modifying source code, all eight Phase 0 hypotheses were verified against the codebase and measurements:
1. **`BoundedCoverCache` retention:** Confirmed retained during reading (`open_book` did not trim/clear `cover_cache`).
2. **Cover cache clear vs. trim:** Full clear would force re-decoding ~35 visible covers when returning to the library (`close_book`). Implemented `trim_for_reader(32, 24 MiB)` instead to reclaim up to `72 MiB` CPU + `72 MiB` VRAM while keeping the visible library viewport hot.
3. **Cover GPU allocations:** Confirmed each cached cover has a live `WgpuAtlas` tile freed by `cx.drop_image`.
4. **`pagecache` scope:** Confirmed `Reader.images` eviction drops both CPU `Arc<RenderImage>` and GPU `WgpuAtlas` tiles (`window.drop_image`).
5. **Reader budget (`512–768 MiB`):** Normal 10-page reading (`112–447 MiB`) is bounded by `keep`; `reader_texture_budget()` (`[384 MiB, 768 MiB]`) acts as a deterministic 4 GB VRAM safety ceiling during continuous/zoomed reading without altering `system_memory_budget()` (`[512 MiB, 3.0 GiB]`).
6. **`8192px` texture clamp:** Unnecessary as a global clamp because `layout::TIERS` caps at `6144px`; `MAX_READER_TEXTURE_DIM = 6144` guards the near-1:1 resize bypass.
7. **Near-1:1 resize bypass threshold:** Tightened from `0.85` to **`0.90`** (`<= 1.23×` pixel count) to protect screentone sharpness while still skipping unnecessary `fast_image_resize` passes on near-native scans.
8. **Resize overhead:** Confirmed `29–67 ms` for `3000×4500` JPEG across `tier 1024–4096`.

---

## 2. Exact Source Files Changed

- [src/imaging.rs](file:///home/sabisho/Projects/yomu/src/imaging.rs):
  - Added `READER_NEAR_NATIVE_SCALE = 0.90`, `MAX_READER_TEXTURE_DIM = 6144`, `should_resize()`, and `decode_reader_fit_bgra(bytes, tier)`.
  - Preserved `decode_fit_bgra` strict box-fit contract and `CatmullRom` screentone quality (`PSNR > 40 dB`).
  - Added unit tests for near-1:1 bypass, moderate/heavy downscale, upscaling, grayscale JPEG, and `4K`/`8K`/`10K` clamping.
- [src/ui/cover_cache.rs](file:///home/sabisho/Projects/yomu/src/ui/cover_cache.rs):
  - Added `BoundedCoverCache::trim_for_reader(max_entries, max_bytes, window, cx)`.
- [src/pagecache.rs](file:///home/sabisho/Projects/yomu/src/pagecache.rs):
  - Added `MIN_READER_TEXTURE_BUDGET_BYTES` (`384 MiB`), `MAX_READER_TEXTURE_BUDGET_BYTES` (`768 MiB`), `reader_texture_budget()`, and unit test assertions.
- [src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs):
  - `open_book`: calls `cover_cache.trim_for_reader(32, 24 * 1024 * 1024, window, cx)`.
  - `sync_reader`: uses `pagecache::reader_texture_budget()` for eviction planning.
  - `request_page`: calls `imaging::decode_reader_fit_bgra(&bytes, tier)`.

---

## 3. Validation & Measured Results

- **Formatting, Type Check & Lint (`devenv shell`):**
  - `cargo fmt --all -- --check`: **PASS** (exit `0`)
  - `cargo check --all-targets --all-features`: **PASS** (exit `0`)
  - `cargo clippy --all-targets --all-features -- -D warnings`: **PASS** (exit `0`, 0 warnings)
- **Full Test Suite (`cargo test --all-targets`):**
  - **511 active tests passed** (`223` lib + `288` bin), `0` failed, `18` ignored.
- **Release Benchmarks:**
  - `perf_frames_during_a_slide`: `460` frames — Mean `0.46 ms`, Median `0.45 ms`, p95 `0.63 ms`, Max `0.81 ms` (vs `0.89 ms` baseline).
  - `perf_end_to_end_page_pipeline` (`2400×3600` JPEG -> Tier 2048): `160.49 ms` (`CatmullRom` preserved).
  - `perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`: `35.04 MB -> 35.97 MB` (`+0.93 MB` drift, `0` FD/texture leaks).

---

## 4. Remaining Limitations & Recommendations

- **Upstream GPUI/WGPU Constraints (Unchanged in Phase A):** `gpui-fast-wgpu`'s `swizzle_upload_data` still performs a `bytes.to_vec()` copy on `Bgra8Unorm` uploads, `WgpuAtlas` uses `mip_level_count: 1`, and `gpui-fast::RenderImage` retains CPU `Frame` buffers alongside GPU textures.
- **Unverified Metrics:** Live per-process VRAM bytes, physical Wayland compositor frame timings, 30/60-minute interactive reading soaks, and macOS/Windows runtimes remain **UNVERIFIED**.
