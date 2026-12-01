# Yomu — Interactive Rendering & Wayland Benchmark Report

**Date:** 2026-11-30  
**Environment:** NixOS Linux `7.3.6` (`x86_64`, Wayland `wayland-0`), Intel Core i5-10300H (4C/8T), 15 GiB RAM, NVIDIA GeForce GTX 1650 (4 GiB, driver `620.73.04`) + Intel UHD Graphics (`i915`), `rustc 1.99.0`, `--release` (`lto = "thin"`).

---

## 1. Frame Pacing & Animation Measurements

### 1.1 Headless GPUI Fast Release Frame Pacing (`perf_frames_during_a_slide`)
- **Workload:** 460 animated page-slide frames (view update + layout + paint into headless `TestAppContext`).
- **Measured Latency:** Mean `0.46 ms`, Median `0.44 ms`, p95 `0.54 ms`, Max `0.89 ms`.
- **Budget Margin:**
  - `60 Hz` (`16.67 ms`): `18.7×` headroom at max frame time.
  - `120 Hz` (`8.33 ms`): `9.4×` headroom at max frame time.
  - `144 Hz` (`6.94 ms`): `7.8×` headroom at max frame time.

### 1.2 Library Grid & Continuous Reader Frame Math (`perf_stage7_*`)
- **10,000-Book Virtual Grid Scroll:** `0.002 ms` cached frame (`18.476 ms` full invalidation).
- **10,000-Page Continuous Reader:** `101.7 ns` settle/binary search + `9.5 ns` page counter (`0.111 µs` total).

---

## 2. Live Wayland Process Telemetry (`./target/release/yomu`)

### 2.1 Idle Library Baseline (`5 s..13 s` window)
- **VmRSS:** `173,208–173,276 kB` (`169.2 MiB`), `Threads`: `24`.
- **Idle CPU:** `0.000%` (`0` utime ticks, `0` stime ticks).
- **Voluntary Context Switches:** `4` over `8 s` (`0.5 / sec`).

### 2.2 Live 4K / 8K / 10K CBZ Import (`test_resolutions.cbz`: `3840×2160`, `7680×4320`, `10000×7000` PNGs)
- **t = 2 s:** `VmRSS = 214,356 kB` (`209.3 MiB`), `VmHWM = 242,416 kB` (`236.7 MiB`), `Threads = 24`.
- **t = 5 s:** `VmRSS = 213,920 kB` (`208.9 MiB`).
- **t = 8 s:** `VmRSS = 213,476 kB` (`208.5 MiB`).
- **Observation:** `jemalloc` (`madvise(MADV_DONTNEED)`) reclaimed ~28 MiB of transient 4K decode/cover-resize buffers back to the OS within seconds.

---

## 3. Reader Pipeline & Texture Upload Latency

- **Cache Hit (`perf_cache_hit_vs_miss_transition`):** `33.9 ns` (`Arc` clone).
- **Cold Cache Miss (`perf_end_to_end_page_pipeline`, 2400×3600 JPEG -> Tier 2048):** `154.01 ms` total (`17.08 ms` inflate + `140.31 ms` decode/CatmullRom resize).
- **UI-Thread Upload Overhead (Identified via Code Audit, `wgpu_atlas.rs:261-270, 386-397`):**
  - First `paint_image` of a decoded page triggers `swizzle_upload_data` (`bytes.to_vec()`), copying `11.2 MiB` (Tier 2048) to `44.7 MiB` (Tier 4096) on the **UI thread** before `queue.write_texture`.
  - On a `60 Hz` (`16.67 ms`) or `120 Hz` (`8.33 ms`) frame budget, a `44.7 MiB` UI-thread `memcpy` + `queue.write_texture` staging copy can cause a single-frame upload spike during rapid scrubbing into unuploaded pages.

---

## 4. Measurement Limitations

- **Compositor Frame Timings & Live Input Automation:** `perf`, `heaptrack`, `vulkaninfo`, and GPU timestamp queries are unavailable in this environment, and automated Wayland GUI input (rapid scrolling/zooming inside an active reader window) was not driven end-to-end. Headless `TestAppContext` measures CPU layout/paint only; physical Wayland scanout jitter, actual compositor presentation latency, and per-process VRAM bytes remain **UNVERIFIED**.

---

## 5. Phase A Post-Implementation Measurements (2026-11-30)

- **Headless Slide Frame Pacing (`perf_frames_during_a_slide`, release):** `460` frames — Mean `0.46 ms`, Median `0.45 ms`, p95 `0.63 ms`, Max `0.81 ms` (max improved from `0.89 ms`).
- **E2E 2400×3600 JPEG -> Tier 2048 (`perf_end_to_end_page_pipeline`, release):** `160.49 ms` total (`17.82 ms` inflate + `145.80 ms` decode/CatmullRom resize; `scale = 0.569 < 0.90`, so full `CatmullRom` quality is preserved).
- **Isolated 100-Cycle Lifecycle (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`):** `35.04 MB -> 35.97 MB` (`+0.93 MB` drift, `0` FD/texture leaks); Full App Lifecycle: `121.22 MB -> 121.23 MB`.

---

## 6. Phase C Post-Implementation Measurements (2026-12-01)

- **Headless Slide Frame Pacing (`perf_frames_during_a_slide`, release):** `460` frames — Mean `0.44 ms`, Median `0.44 ms`, p95 `0.49 ms`, Max `0.63 ms` (max improved further from `0.81 ms` to `0.63 ms`).
- **Phase C Upload-Size Lifecycle (`perf_phase_c_upload_sizes`, release):** `2048×2048` (`16.0 MiB`), `4096×4096` (`64.0 MiB`), `6144×6144` (`144.0 MiB`) `RenderImage` `drop_image` median `0.000 ms`; `Bgra8Unorm` uploads bypass `PendingUpload` (`bytes.to_vec()`), eliminating `16–144 MiB` UI-thread heap allocations.
- **E2E 2400×3600 JPEG -> Tier 2048 (`perf_end_to_end_page_pipeline`, release):** `161.53 ms` total (`18.09 ms` inflate + `143.78 ms` decode/resize + `0.00 ms` `RenderImage` wrapping).
- **Isolated 100-Cycle Lifecycle (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`):** `35.61 MB -> 36.47 MB` (`+0.87 MB` drift, `0` leaked FDs/textures); Full App Lifecycle: `119.83 MB -> 119.89 MB`.
- **Live Wayland Smoke Check (`./target/release/yomu`):** Alive at `t = 3 s` (`169.6 MiB` RSS, clean `SIGTERM` exit).

---

## 7. Phase D Post-Implementation Measurements (2026-12-01)

- **Real Vulkan GPU Standalone Upload + Mipmap Latency (`phase_d_gpu_bench`, NVIDIA GeForce GTX 1650):**
  - `2048×2048`: `3.35 ms` insert+write + `1.16 ms` mipmap = `4.51 ms` (`16.0 -> 21.3 MiB` VRAM).
  - `4096×4096`: `12.86 ms` insert+write + `2.75 ms` mipmap = `15.61 ms` (`64.0 -> 85.3 MiB` VRAM).
  - `6144×6144`: `36.62 ms` insert+write + `7.31 ms` mipmap = `43.93 ms` (`144.0 -> 192.0 MiB` VRAM).
  - `8192×8192`: `90.51 ms` insert+write + `53.72 ms` mipmap = `144.23 ms` (`256.0 -> 341.3 MiB` VRAM).
- **Headless Slide Frame Pacing (`perf_frames_during_a_slide`, release):** `460` frames — Mean `0.46 ms`, Median `0.43 ms`, p95 `0.67 ms`, Max `0.75 ms`.
- **Isolated 100-Cycle Lifecycle (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`):** `35.04 MB -> 36.04 MB` (`+1.00 MB` drift, `0` leaked FDs/textures); Full App Lifecycle: `116.20 MB -> 116.21 MB`.
- **Live Wayland Smoke Check (`./target/release/yomu`):** Alive at `t = 3 s` (`173.25 MiB` RSS, clean `SIGTERM` exit).
