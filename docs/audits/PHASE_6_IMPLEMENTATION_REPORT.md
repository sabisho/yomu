# Phase 6 Implementation Report — Performance Profiling, Memory Optimization & Runtime Efficiency

**Date:** 2026-11-27  
**Environment:** NixOS Linux `7.3.5` (`x86_64`, Wayland `wayland-0`), Intel Core i5-10300H (4c/8t @ 2.50 GHz), 16 GiB RAM, `rustc 1.99.0`, `gpui-kit 0.11.0`, `gpui-fast 0.1.19`, `tikv-jemallocator 0.7.0`, `--release`.

---

## 1. Baseline Measurements

Full baseline documented in [`docs/audits/PHASE_6_PERFORMANCE_AUDIT.md`](PHASE_6_PERFORMANCE_AUDIT.md):
- **Live Wayland 2s Startup (`./target/release/yomu --no-restore`):** `VmRSS = 194,840 kB`, `VmHWM = 194,840 kB`, `Threads = 24`, 2s startup CPU avg `21.7%`.
- **Headless Lifecycle (`perf_stage5_deep_memory_and_ssd_io_audit`):** 100 open/navigate/close cycles drifted only `+0.58 MB` (`58.46 MB` -> `59.04 MB`, `80` open FDs, `0` waiting texture garbage).
- **Navigation & Cache (`perf_real_world_presentation_and_navigation_breakdown`):** Cache hit `p50 = 39.0 ns` (`p99 = 42.0 ns`); cold miss `p50 = 71.21 ms` (2400x3600 JPEG -> Tier 2048); dynamic zoom `p50 = 18.0 ns`.
- **End-to-End Page Pipeline (`perf_end_to_end_page_pipeline`):** `148.72 ms` (`17.10 ms` archive read/inflate, `131.40 ms` JPEG decode & Catmull-Rom resize).
- **Continuous Layout & Virtual Grid (`perf_stage7_*`):** 10,000-page continuous frame math `0.065 µs`; 10,000-book cached scroll frame `0.001 ms`.
- **Persistence & CBR/RAR (`perf_stage6b_*`, `perf_stage6c_*`):** `7.35 µs` progress save serialization (`1.06 KB`); `7.92 ms` for 200-page CBR sequential read (`39.58 µs/page`).

---

## 2. Profiling Methodology

- Executed all 18 `#[ignore]` release-mode benchmarks (`cargo test --release --lib` and `cargo test --release --bin yomu -- --ignored --nocapture --test-threads=1`).
- Measured live Wayland process `VmRSS`, `VmHWM`, `Threads`, and startup CPU via `/proc/$PID/status` and `ps`.
- Audited `src/imaging.rs`, `src/pagecache.rs`, `src/app/reader_controller.rs`, `src/ui/cover_cache.rs`, and `src/archive.rs` line-by-line to distinguish real bottlenecks from already-optimized paths.

---

## 3. Identified Bottlenecks

- **Non-JPEG RGB -> BGRA Conversion (`src/imaging.rs` — `rgb_to_bgra`):** Used `Vec::with_capacity` + `bgra.extend_from_slice(&[src[2], src[1], src[0], 255])` per pixel, incurring per-pixel capacity checks and scalar byte appends.
- **Confirmed Already-Optimal Subsystems (Left Untouched):**
  - `pagecache::plan_eviction_with_keep` already skips sorting when `total <= budget` and only collects evicted indices.
  - `BoundedCoverCache`, `DecodeAdmissionController`, `RarSession`, `ProgressStore`, `LibraryRowCache`, and `ContinuousLayoutCache` are already sub-millisecond and memory-bounded.

---

## 4. Memory Lifecycle Findings

- Memory plateaus cleanly across 100 reader open/navigate/close cycles (`+0.58 MB` net drift, `0` leaked FDs, `0` leaked textures).
- `pagecache::system_memory_budget()` scales adaptively (`512 MiB`–`3.0 GiB`, 1/8th host RAM), and `DecodeAdmissionController` bounds concurrent in-flight decode reservations (`50%` of system budget, 75% cap for prefetch).

---

## 5. CPU Findings

- Zero idle frame-spinning in library or reader (`INERTIA_STILLNESS_THRESHOLD` coalesced 35 ms timer; `handle_wheel` returns `false` on `TouchPhase::Moved` and zero/non-finite deltas).
- 10,000-book scroll frames and 10,000-page continuous reader settle/counter math each execute in `< 2 µs`.

---

## 6. GPU Findings & Measurement Limitations

- Unused `RenderImage`s are explicitly freed via `window.drop_image(...)` in `Yomu::drain_garbage`, `sync_reader` eviction, and `BoundedCoverCache`.
- **Limitation:** GPUI/wgpu does not expose per-allocation VRAM telemetry; GPU memory is bounded indirectly by `pagecache::system_memory_budget()` and `BoundedCoverCache` (256 entries).

---

## 7. Changes Implemented

- **[`src/imaging.rs`](../../src/imaging.rs) (`rgb_to_bgra`):** Replaced per-pixel `bgra.extend_from_slice(&[src[2], src[1], src[0], 255])` with pre-sized `vec![0u8; total * 4]` and `bgra.as_chunks_mut::<4>().0.iter_mut().zip(&chunks[..total])`, eliminating per-pixel capacity checks and enabling SIMD auto-vectorization for non-JPEG RGB page decodes (PNG, WebP, AVIF, JXL).

---

## 8. Before / After Benchmark Comparisons

| Metric | Before (Stage A) | After (Stage E) | Notes |
|---|---|---|---|
| `perf_end_to_end_page_pipeline` (JPEG 2400x3600 -> Tier 2048) | `148.72 ms` (`131.40 ms` decode+resize) | `148.71 ms` (`128.75 ms` decode+resize) | Unchanged within noise (JPEG path uses `zune-jpeg` direct BGRA output) |
| Live Wayland 2s Startup (`VmRSS` / `VmHWM`) | `194,840 kB` (~190.3 MiB) | `188,548 kB` (~184.1 MiB) | Normal run-to-run variance on Wayland/wgpu startup |
| `rgb_to_bgra` | Per-pixel `extend_from_slice` | `as_chunks_mut::<4>()` direct store | No dedicated standalone RGB microbenchmark; verified functionally by `rgb_scales_down_and_converts_to_bgra` |

---

## 9. Test and Validation Results

Executed inside `devenv shell`:
- `cargo fmt --all -- --check` — **exit code 0**
- `cargo check --all-targets` — **exit code 0**
- `cargo check --bin yomu --features x11` — **exit code 0**
- `cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `cargo test --all-targets` — **exit code 0**
  - `src/lib.rs` (`--lib`): **190 passed, 0 failed, 2 ignored**
  - `src/main.rs` (`--bin yomu`): **258 passed, 0 failed, 16 ignored**
  - **Total:** **448 active tests passing**, 0 failed, 18 ignored benchmarks.
- `cargo build --release --bin yomu` — **exit code 0**

---

## 10. Remaining Bottlenecks

- **Cold-Miss High-Resolution Image Decode & Resampling (~70–200 ms):** Inherent CPU cost of decoding 2400x3600–3000x4500 images and Catmull-Rom convolution; already hidden from the user on sequential reading via `PREFETCH_AHEAD = 5` / `PREFETCH_BEHIND = 3` (`22.5–42 ns` cache hit).

---

## 11. Deferred Optimizations

- **Single-Pass JPEG Header + Decode in `request_page`:** `imaging::probe_dimensions` and `imaging::decode_fit_bgra` each parse JPEG headers (~0.05 ms vs 70–150 ms decode); deferred to keep `probe_dimensions` cleanly decoupled.
- **Interactive Wayland Steady-State Idle CPU / VRAM Profiling:** Interactive long-session Wayland compositor profiling remains **UNVERIFIED** in this headless/automated environment.
