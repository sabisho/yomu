# Yomu — Final Performance Audit Report (Phase E)

**Date:** 2026-12-01  
**Hardware & OS:** NixOS Linux (`x86_64`, Wayland `wayland-0`), Intel Core i5-10300H (4C/8T), 15 GiB RAM, NVIDIA GeForce GTX 1650 (Vulkan, `max_texture_dimension_2d = 32768`)  
**Toolchain:** `rustc 1.99.0`, Rust 2024, `gpui-kit 0.11.0`, `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (vendored patch), `wgpu 30.0.1`, `tikv-jemallocator` (Linux GNU)

---

## 1. Executive Summary

Across Phases 1–4, A, B, C, D, and D.1, Yomu's CPU, memory, persistence, archive, and GPU rendering pipelines have been systematically measured and optimized. In this final Phase E audit, all **513 active unit/UI tests** and **19/19 release performance benchmarks** pass with zero regressions.

---

## 2. Repeatable Workload Matrix (Current Measured Baseline)

| Workload | Measurement | Source |
|---|---|---|
| **Application Idle (Live Wayland)** | `169.5 MiB` `VmRSS` (`173,548 kB`), `24` threads, `0.25/sec` voluntary ctx switches (`2` over `8 s`), `0` non-voluntary preemptions | `./target/release/yomu` (`wayland-0`) |
| **CBZ Import on Wayland (`2048×3072` + `4096×6144`)** | Peak `224.4 MiB` `VmHWM`, settled `205.0 MiB` `VmRSS` (`19.4 MiB` reclaimed by `jemalloc`), `0` errors | `./target/release/yomu test_phase_d1.cbz` |
| **Batch Import Persistence (1,000 books)** | `5` coalesced writes (`10.63 MB`, `0.53 s`) vs `1,000` uncoalesced (`686.07 MB`, `1.52 s`); `-99.5%` writes, `-98.5%` bytes | `perf_stage3_batch_import_write_volume_and_durability` |
| **Memory Snapshot Clone (5,000 books)** | `0.726 ms` (`Arc<BTreeMap>`) vs `42.827 ms` deep clone (`59.0×` faster on UI thread) | `perf_stage3_memory_snapshot_cloning_and_retention` |
| **CBR/RAR Session (200 pages)** | `7.256 ms` total (`36.28 µs/page`, `1` open, `200` scans) vs `O(N^2)` baseline | `perf_stage6c_cbr_remediated` |
| **Reader Cache Hit vs Cold Miss (`2400×3600` -> Tier 2048)** | Hit: `~58 ns` (`Arc` clone); Cold Miss: `p50 = 121.17 ms`, `p95 = 166.23 ms`; E2E: `170.77 ms` (`35.98 ms` inflate + decode/resize) | `perf_real_world_presentation_and_navigation_breakdown`, `perf_end_to_end_page_pipeline` |
| **Slide Frame Pacing (460 frames, headless)** | Mean `0.89 ms`, Median `0.82 ms`, p95 `0.99 ms`, Max `5.32 ms` (well within `16.67 ms` 60 Hz / `8.33 ms` 120 Hz / `6.94 ms` 144 Hz) | `perf_frames_during_a_slide` |
| **100 Open/Navigate/Close Cycles** | `35.55 MB -> 36.57 MB` (`+1.02 MB` drift), `75 -> 75` FDs, `0` leaked textures; Full App `116.88 MB -> 112.90 MB` | `perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1` |

---

## 3. Architecture & Complexity Assessment

- **Archive Pooling (`ARCHIVE_POOL`, max 4 handles/path) & `RarSession`:** Appropriate and minimal; eliminates redundant ZIP central directory parses and quadratic RAR rewinds.
- **Image Decode Pipeline (`zune-jpeg`, `CatmullRom`, `scale >= 0.90` bypass, `MAX_READER_TEXTURE_DIM = 6144`):** High quality (`PSNR > 40 dB`), safe against oversized textures.
- **Theme Watcher (`watch_custom_theme_file`, `5000 ms` metadata stat):** `0.25/sec` idle context switches; zero idle disk read I/O.
- **Limitations:** `perf`, `heaptrack`, `wtype`, `ydotool`, `grim`, and `vulkaninfo` are unavailable in this environment, so CPU flamegraphs, compositor scanout jitter, and live driver VRAM counters remain **UNVERIFIED**.
