# Yomu — Performance Baseline

**Measurement Date:** 2026-11-30  
**Commit / Branch:** `main` (`9f9f964`, with local unstaged working-tree changes present prior to audit)

---

## 1. Environment & Hardware Specifications

- **OS / Kernel:** NixOS Linux `7.3.6` (`x86_64`, Wayland session `wayland-0`, `XDG_RUNTIME_DIR=/run/user/1000`)
- **CPU:** Intel(R) Core(TM) i5-10300H CPU @ 2.50GHz (4 cores / 8 threads)
- **Memory:** 15 GiB RAM (15 GiB Swap)
- **GPU:** NVIDIA GeForce GTX 1650 (4096 MiB VRAM, driver `620.73.04`) + Intel integrated graphics
- **Compiler & Toolchain:** `rustc 1.99.0 (b940084d7 2026-09-28)`, `cargo 1.99.0`, `valgrind 3.27.1` (`perf`, `heaptrack`, `cargo-flamegraph`, `vulkaninfo` not installed in environment)
- **Build Profile:** `--release` (`lto = "thin"`, `codegen-units = 4`, `strip = true`)
- **Allocator:** `tikv-jemallocator 0.7.0` (`cfg(all(target_os = "linux", target_env = "gnu"))`)
- **UI Framework:** `gpui-kit = 0.11.0`, `gpui-fast = 0.1.19`, `gpui-fast-wgpu = 0.1.19`, `wgpu = 30.0.1`

---

## 2. Test Suite & Validation Baseline

Executed `devenv shell cargo test --all-targets`:
- **Library Unit Tests (`src/lib.rs`):** `221 passed; 0 failed; 2 ignored` (finished in `6.99 s`)
- **Binary UI/Integration Tests (`src/main.rs`):** `288 passed; 0 failed; 16 ignored` (finished in `19.14 s`)
- **Total Active Tests:** `509 passed; 0 failed` (`18 ignored` performance benchmarks)

Executed `devenv shell cargo test --release perf_ -- --ignored --nocapture`:
- **Result:** `15 passed; 1 failed` (`tests::perf_stage6b_persistence_baseline` panicked at `src/tests.rs:9176:25` due to Phase 7's `verified_on_disk` guard on `Library::save`).

---

## 3. Live Wayland Process Baseline (`./target/release/yomu`)

Measured with isolated `YOMU_DATA_DIR` and `XDG_CONFIG_HOME` in `/tmp` over a 10-second window:

| Metric | Value (t = 2 s) | Value (t = 10 s) | Notes |
|---|---|---|---|
| **VmRSS** | `174,080 kB` (`170.0 MiB`) | `174,080 kB` (`170.0 MiB`) | Stable; zero growth |
| **VmHWM** | `174,080 kB` | `174,080 kB` | Peak = steady state |
| **Threads** | `24` | `24` | GPUI/wgpu/tokio/executor threads |
| **Idle CPU (2 s..10 s)** | — | `0.000%` (`0` utime, `0` stime ticks) | Zero idle render frames |
| **Voluntary Context Switches** | — | `10` over `8 s` (`1.2 / sec`) | Driven by `watch_custom_theme_file` 1.5 s timer + event loop |
| **NVIDIA `pmon`** | — | No `yomu` entry on discrete GPU | `wgpu` used integrated/non-NVIDIA path or idle |

---

## 4. Release Benchmark Measurements

### 4.1 Library Grid Virtualization & Scaling (`perf_stage4_*`, `perf_stage7_*`)
| Library Size | Initial Partition (Sort + Chunk) | Cached Frame (144 Hz Scroll) | Viewport Cards |
|---|---|---|---|
| **100 Books** | `0.153 ms` | `0.0038 ms` | ~35 |
| **1,000 Books** | `1.953 ms` (`1.605 ms` in Stage 7) | `0.0041 ms` (`0.002 ms`) | ~35 |
| **5,000 Books** | `8.978 ms` (`8.469 ms` in Stage 7) | `0.0051 ms` (`0.003 ms`) | ~35 |
| **10,000 Books** | `19.887 ms` (`18.476 ms` in Stage 7) | `0.0040 ms` (`0.002 ms`) | ~35 |

### 4.2 Reader Navigation, Decoding & Layout (`perf_*`)
- **Cache Hit (`perf_cache_hit_vs_miss_transition`):** `33.9 ns` (`Arc` clone) vs `154.06 ms` cold miss (`4,542,734x` speedup).
- **Sequential Navigation (`perf_real_world_presentation_and_navigation_breakdown`, 2400×3600 JPEG -> Tier 2048):**
  - Cache Hit: `p50 = 58.0 ns`, `p95 = 62.0 ns`, `p99 = 67.0 ns`
  - Cold Miss: `p50 = 144.42 ms`, `p95 = 151.83 ms`, `p99 = 151.83 ms`
  - Dynamic Zoom Geometry: `p50 = 18.0 ns`, `p95 = 21.0 ns`, `p99 = 24.0 ns`
- **End-to-End Pipeline (`perf_end_to_end_page_pipeline`, 2400×3600 JPEG -> Tier 2048):** `174.90 ms` total (`22.91 ms` archive read & inflate; SIMD decode + Catmull-Rom resize dominates).
- **Decode & Resize per Tier (`perf_decode_cost_per_tier`, 3000×4500 JPEG, 7.5 MB):**
  - Resize only (`3000x4500 -> 1365x2048`): Lanczos3 `419 ms`, CatmullRom `299 ms`, Triangle `237 ms`
  - Tier 1024: `178 ms` (`2.8 MB`) | Tier 1536: `177 ms` (`6.3 MB`) | Tier 2048: `192 ms` (`11.2 MB`)
  - Tier 3072: `203 ms` (`25.2 MB`) | Tier 4096: `217 ms` (`44.7 MB`) | Tier 6144 (unscaled): `158 ms` (`54.0 MB`)
- **Slide Animation Frames (`perf_frames_during_a_slide`, 460 frames, headless):** mean `0.84 ms`, median `0.85 ms`, p95 `0.98 ms`, max `1.10 ms`.
- **Continuous Reader Math (10,000 pages, `perf_stage7_*`):** `101.7 ns` settle/binary search + `9.5 ns` page counter (`0.111 µs` total).

### 4.3 Archive & Persistence (`perf_stage6b_*`, `perf_stage6c_*`, `perf_stage3_*`)
- **CBR/RAR Session (`perf_stage6c_cbr_remediated`, 200 pages):** `6.794 ms` total (`33.97 µs/page`, `1` open, `200` header scans) vs baseline `230.66 ms` (`200` opens, `20,100` header scans).
- **Progress Persistence (`perf_stage6b_remediated_progress_persistence`, 10,000 books):** `10.17 µs` serialize, `5.02 ms` disk write, `1.06 KB` (`1087 bytes`) payload, `0` bytes to `library.json`.
- **Batch Import Persistence (`perf_stage3_batch_import_write_volume_and_durability`, 1,000 books):** `5` coalesced writes (`10.63 MB`, `0.07 s`) vs `1,000` uncoalesced (`686.07 MB`, `1.68 s`).
- **Memory Snapshot Clone (`perf_stage3_memory_snapshot_cloning_and_retention`, 5,000 books):** `1.029 ms` (`Arc<BTreeMap>`) vs `36.591 ms` (deep clone).
- **Theme Watcher Stat (`perf_stage3_theme_monitoring_syscall_and_read_audit`):** `1.04 µs` stat vs `4.16 µs` content read+hash.

### 4.4 Isolated Lifecycle Memory Drift (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`)
- **100 Open/Navigate/Close Cycles:** Baseline `35.47 MB` -> Peak `36.36 MB` -> Post `36.36 MB` (`+0.88 MB` drift, `75 -> 75` FDs, `0` leaked textures).
- **50 Direct Book Switches:** `38.43 MB` -> `38.60 MB`.
- **Continuous Mode + Dynamic Zoom:** `39.77 MB` -> `40.00 MB`.
- **Full App Lifecycle:** `119.84 MB` -> `119.85 MB`.

---

## 5. Measurement Limitations & Unverified Metrics
- **Missing Linux Profilers:** `perf`, `heaptrack`, `cargo-flamegraph`, and `vulkaninfo` are not installed in this environment; CPU flamegraphs and live Vulkan VRAM allocation breakdowns were not captured.
- **Headless vs. Compositor Rendering:** Headless `TestAppContext` benchmarks measure CPU layout/paint time without physical Wayland scanout or GPU shader execution.
- **Interactive Workloads:** Live Wayland scrolling, zooming, and 10,000-book interactive UI responsiveness were not interactively driven; they rely on headless benchmarks plus live idle process telemetry.

---

## 6. Reproducibility Commands

```sh
# Full test suite
devenv shell cargo test --all-targets

# Release performance benchmarks
devenv shell cargo test --release perf_ -- --ignored --nocapture

# Isolated memory lifecycle benchmark (avoids parallel test RSS noise)
devenv shell cargo test --release --bin yomu perf_stage5_deep_memory_and_ssd_io_audit -- --ignored --nocapture --test-threads=1
```

---

## 7. Post-Optimization Measured Results (Phases 1–4 Complete)

- **Test Suite (`devenv shell cargo test --all-targets`):** `510` active tests passed (`222` lib + `288` bin), `0` failed, `18` ignored; `cargo fmt --all -- --check` and `cargo clippy --all-targets --all-features -- -D warnings` passed with exit code `0`.
- **Release Benchmarks (`devenv shell cargo test --release perf_ -- --ignored --nocapture`):** **18 / 18 passed** (`2` lib + `16` bin, `0` failed — `perf_stage6b_persistence_baseline` resolved).
- **Live Wayland Idle (`./target/release/yomu`, `5 s..13 s` window):**
  - `VmRSS`: `173,208–173,276 kB` (`169.2 MiB`, down from `174,080 kB`)
  - `Idle CPU`: `0.000%` (`0` utime/stime ticks)
  - `Voluntary Context Switches`: `4` over `8 s` (`0.5 / sec`, **-60% idle wakeups** vs `1.2 / sec` baseline)
- **Isolated Lifecycle Memory (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`):**
  - 100 Open/Navigate/Close cycles: `34.98 MB -> 36.00 MB` (`+1.02 MB`, `0` FD/texture leaks)
  - Full App Lifecycle: `113.03 MB -> 113.03 MB` (down from `119.84 MB`)
- **E2E JPEG Pipeline (`perf_end_to_end_page_pipeline`, 2400×3600 -> Tier 2048):** `154.01 ms` (isolated post-Phase 2 run; `CatmullRom` screentone PSNR > 40 dB preserved).
