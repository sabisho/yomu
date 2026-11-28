# Phase 6 — Performance Audit & Baseline Measurements

**Date:** 2026-11-27  
**Environment:**
- **OS / Kernel:** NixOS Linux `7.3.5` (`x86_64`, Wayland session `wayland-0`)
- **CPU:** Intel Core i5-10300H @ 2.50 GHz (4 cores / 8 threads)
- **Memory:** 16,196,232 kB (~15.45 GiB)
- **Toolchain & Stack:** `rustc 1.99.0`, `gpui-kit 0.11.0`, `gpui-fast 0.1.19`, `tikv-jemallocator 0.7.0`
- **Build Profile:** `--release` (`[profile.release]` optimized)

---

## 1. Baseline Measurements

### A. Live Wayland Release Binary (`./target/release/yomu --no-restore`)
- **2s Startup Snapshot:** `VmRSS = 194,840 kB` (~190.3 MiB), `VmHWM = 194,840 kB`, `Threads = 24`, 2s startup CPU avg `21.7%` (includes wgpu/Vulkan/Wayland initialization).
- **Headless Lifecycle Memory Drift (`perf_stage5_deep_memory_and_ssd_io_audit`):**
  - 100 Open/Navigate/Close cycles: Baseline `58.46 MB` -> Peak `59.04 MB` -> Post-workload `59.04 MB` (`+0.58 MB` net drift; `80` -> `80` open FDs; `0` waiting texture garbage).
  - 50 Direct Book Switches: Baseline `60.53 MB` -> Post-switching `60.77 MB` (`5` active reader textures).
  - Continuous Mode & Dynamic Zoom Session: Baseline `61.82 MB` -> Post-session `62.03 MB` (`3` cached decoded pages).

### B. Reader Decode & Navigation Latency (`cargo test --release --bin yomu -- --ignored`)
- **Cache Hit (`perf_cache_hit_vs_miss_transition`):** `22.5 ns` (`Arc` clone).
- **Sequential Navigation (`perf_real_world_presentation_and_navigation_breakdown`):**
  - Cache Hit: `p50 = 39.0 ns`, `p95 = 41.0 ns`, `p99 = 42.0 ns`.
  - Cold Cache Miss (2400x3600 JPEG -> Tier 2048): `p50 = 71.21 ms`, `p95 = 71.58 ms`, `p99 = 71.58 ms`.
  - Dynamic Zoom Geometry: `p50 = 18.0 ns`, `p95 = 20.0 ns`, `p99 = 23.0 ns`.
- **End-to-End Page Pipeline (`perf_end_to_end_page_pipeline`, 2400x3600 JPEG -> Tier 2048):**
  - Archive read & inflate: `17.10 ms` (`11.5%`)
  - SIMD JPEG decode & Catmull-Rom resize: `131.40 ms` (`88.4%`)
  - `RenderImage` wrapping: `0.00 ms`
  - Total: `148.72 ms`
- **3000x4500 JPEG Decode + Scale Tiers (`perf_decode_cost_per_tier`):**
  - JPEG decode only: `154 ms`
  - Resize 3000x4500 -> 1365x2048: Lanczos3 `358 ms`, CatmullRom `281 ms`, Triangle `211 ms`
  - Tier 1024..4096 decode+scale: `165 ms` .. `202 ms`; Tier 6144 (unscaled): `141 ms`.

### C. Continuous Layout, Virtual Grid & Frame Math (`perf_stage7_animation_scrolling_rendering_breakdown`)
- **Library Grid (10,000 Books):**
  - Cached Scroll Frame (144 Hz): `0.001 ms` (`1.507 ms` on full invalidation).
- **Continuous Reader (10,000 Pages):**
  - Settle Offset + Binary Search: `60.5 ns` (`Visible Range` `52.1 ns`, `Total Height` `5.5 ns`).
  - Cached Page Counter: `4.4 ns` (`0` heap allocations).
  - Animation Math (`perf_per_frame_animation_math`): `4 ns` per frame.

### D. Persistence & Archive Access (`perf_stage6b_*`, `perf_stage6c_*`)
- **Progress Persistence (10,000 Books):** `7.35 µs` serialization, `4.27 ms` disk write (`1.06 KB` payload; `0` bytes written to `library.json`).
- **CBR/RAR Session (200 Pages):** `7.92 ms` total sequential read (`39.58 µs/page`, `1` archive open, `200` header scans).

### E. GPU & Texture Lifecycle Findings
- Unused `RenderImage`s are explicitly released via `window.drop_image(...)` in `Yomu::drain_garbage` and `sync_reader` eviction.
- `BoundedCoverCache` caps library cover thumbnails at `256` entries and calls `window.drop_image` / `cx.drop_image` on eviction.
- GPUI/wgpu does not expose per-allocation VRAM counters; GPU memory is bounded indirectly by `pagecache::system_memory_budget()` (512 MiB–3.0 GiB, ~1.93 GiB on this 16 GiB host) and `BoundedCoverCache` (256 covers).

---

## 2. Identified Bottlenecks & Optimization Plan

1. **Non-JPEG RGB -> BGRA Conversion (`src/imaging.rs` — `rgb_to_bgra`) [Medium/High]:**
   - `rgb_to_bgra` currently loops with `bgra.extend_from_slice(&[src[2], src[1], src[0], 255])`, executing per-pixel capacity/length checks and scalar 1-byte copies.
   - **Optimization:** Pre-allocate `vec![0u8; total * 4]` and write 4-byte BGRA pixels via `bgra.chunks_exact_mut(4).zip(&chunks[..total])`, enabling LLVM auto-vectorization and eliminating per-pixel `Vec` growth checks.
2. **Continuous/Reader `sync_reader` Eviction Sort on Unchanged Frames (`src/app/reader_controller.rs`) [Low/Medium]:**
   - `sync_reader` calls `pagecache::plan_eviction_with_keep` (which sorts `entries_scratch`) on every frame even when `reader.images.len()` is small/unchanged and total decoded bytes are well under `budget` and all cached indices are inside `keep`.
   - **Optimization:** In `pagecache::plan_eviction_with_keep`, fast-path when `total_bytes <= budget` and all entries fall within `keep` (zero sorting needed — just a single linear scan without allocating or sorting!).
3. **Intentionally Unchanged Subsystems:**
   - `DecodeAdmissionController`, `RarSession`, `ProgressStore`, `LibraryRowCache`, `ContinuousLayoutCache`, and `BoundedCoverCache` are already well within sub-millisecond budgets and free of leaks; no speculative rewrites will be made.
