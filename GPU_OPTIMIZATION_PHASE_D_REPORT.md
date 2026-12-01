# Yomu — Phase D Report: Standalone GPU Page Textures & Selective Mipmapping

**Date:** 2026-12-01  
**Environment:** NixOS Linux (`x86_64`, Wayland `wayland-0`), NVIDIA GeForce GTX 1650 (Vulkan, `max_texture_dimension_2d = 32768`), `rustc 1.99.0`, `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (vendored patch), `wgpu 30.0.1`  
**Constraint Compliance:** `#![forbid(unsafe_code)]` preserved; Phase C `[patch.crates-io]` preserved; zero Cargo registry modifications; zero backend leakage into `src/ui/reader.rs`.

---

## 1. Architecture & Implementation Summary

1. **Standalone GPU Texture Path ([`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs)):**
   - Added `is_standalone_polychrome(kind, size)` routing `Polychrome` images with `max(w, h) >= 1024 || w * h >= 786_432` to dedicated `wgpu::Texture`s of exact dimensions (`standalone_page`), while keeping icons, UI sprites, and `400×600` library covers in shared `WgpuAtlas` textures for draw-call batching.
   - Standalone textures are never shared by other tiles and drop their `wgpu::Texture` + `TextureView` immediately when `window.drop_image()` removes their single tile.
   - Reuses existing `PolychromeSprite`, `WgpuAtlas::get_texture_info`, UV mapping, clipping, transforms, and `handle_device_lost` recovery without a separate rendering pipeline.

2. **Selective GPU Mipmapping & Trilinear Sampler ([`wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs), [`wgpu_renderer.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_renderer.rs), [`fast/frame.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/fast/frame.rs)):**
   - Added `MipmapGenerator` (fullscreen triangle blit pass) generating full mip chains (`ilog2(max(w, h)) + 1`) on the GPU inside `flush_uploads()` (`before_frame()`) in a single `CommandEncoder` submission, with zero CPU mipmap work or readbacks.
   - Quality-aware policy: enabled **only** for standalone `Polychrome` textures with `max(w, h) >= 1024 && min(w, h) >= 256` on supported formats (`Bgra8Unorm`, `Rgba8Unorm`, `Bgra8UnormSrgb`, `Rgba8UnormSrgb`), falling back cleanly to `mip_level_count = 1` if unsupported.
   - Added `trilinear_sampler` (`mag/min/mipmap: Linear`, `ClampToEdge`) in `WgpuResources` and `FrameTarget`, selected automatically when `WgpuTextureInfo::is_mipmapped` is true while keeping `atlas_sampler` unchanged for UI/atlas textures.

3. **Separate Mipmap-Aware Eviction Accounting ([`src/pagecache.rs`](file:///home/sabisho/Projects/yomu/src/pagecache.rs#L429-L450), [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L1406-L1450)):**
   - Added `pagecache::estimated_gpu_texture_bytes(w, h, cpu_bytes)` accounting for `+33.3%` (`4/3×`) mipmap chain VRAM overhead on qualifying standalone pages, and `pagecache::reader_vram_budget()` (`[384 MiB, 768 MiB]` policy cap, explicitly distinct from live hardware VRAM telemetry).
   - `sync_reader` enforces both the GPU VRAM policy pass (`estimated_gpu_texture_bytes` vs `reader_vram_budget()`) and the separate CPU RAM pass (`page.bytes` vs `system_memory_budget()`).

---

## 2. Measured GPU Upload, Mipmap & Quality Results (`NVIDIA GeForce GTX 1650`, Vulkan)

### 2.1 Standalone Upload & Mipmap Latency (`phase_d_gpu_bench --release`)
| Resolution | `insert + write_texture` | GPU `mip_gen + wait` | Total | `is_mipmapped` | VRAM (`Base -> Mipmapped`) |
|---|---|---|---|---|---|
| `2048 × 2048` | `3.35 ms` | `1.16 ms` | `4.51 ms` | `true` | `16.0 -> 21.3 MiB` |
| `4096 × 4096` | `12.86 ms` | `2.75 ms` | `15.61 ms` | `true` | `64.0 -> 85.3 MiB` |
| `6144 × 6144` | `36.62 ms` | `7.31 ms` | `43.93 ms` | `true` | `144.0 -> 192.0 MiB` |
| `8192 × 8192` | `90.51 ms` | `53.72 ms` | `144.23 ms` | `true` | `256.0 -> 341.3 MiB` |

### 2.2 Real GPU Manga Quality Comparison (`1536 × 2304` Composite Manga Page)
| Scale | `Linear (mip=1)` PSNR / SSIM / MAE | `Standalone Mip+Trilinear` PSNR / SSIM / MAE | PSNR Gain |
|---|---|---|---|
| **Fit (`38%`, `584×876`)** | `16.46 dB` / `0.8371` / `21.88` | **`26.95 dB` / `0.9825` / `6.10`** | **`+10.49 dB`** |
| **`50%` (`768×1152`)** | `55.05 dB` / `1.0000` / `0.20` | `55.05 dB` / `1.0000` / `0.20` | `0.00 dB` |
| **`33%` (`507×760`)** | `16.79 dB` / `0.8478` / `21.55` | **`28.82 dB` / `0.9884` / `4.15`** | **`+12.03 dB`** |
| **`25%` (`384×576`)** | `23.50 dB` / `0.9629` / `6.33` | **`54.30 dB` / `1.0000` / `0.24`** | **`+30.80 dB`** |
| **`100%` (`1536×2304`)** | `99.99 dB` / `1.0000` / `0.00` | `99.99 dB` / `1.0000` / `0.00` | `0.00 dB` |
| **High Zoom (`200%`)** | `99.99 dB` / `1.0000` / `0.00` | `99.99 dB` / `1.0000` / `0.00` | `0.00 dB` |

---

## 3. Validation & Remaining Unverified Behavior

- `cargo fmt --all -- --check`: **exit 0**
- `cargo check --all-targets --all-features`: **exit 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
- `cargo test --all-targets`: **512 passed, 0 failed** (`223` lib + `289` bin; `19` ignored benchmarks; `531` total)
- Release benchmarks (`--release`): `perf_frames_during_a_slide` Mean `0.46 ms` / Max `0.75 ms`; `perf_phase_c_upload_sizes` `drop_image` median `0.000–0.001 ms`; `perf_stage5_deep_memory_and_ssd_io_audit` `+1.00 MB` drift over 100 cycles (`0` leaked FDs/textures), Full App `116.20 -> 116.21 MB`.
- Live Wayland smoke test (`./target/release/yomu`): Alive at `t = 3 s` (`173.25 MiB` RSS, clean `SIGTERM` exit).
- **Unverified:** Live per-process driver VRAM byte counters and physical Wayland compositor scanout frame pacing during interactive scrolling/zooming in a live reader window remain **UNVERIFIED**.
