# Yomu — Phase D.1 Report: GPU Texture Reliability & Interactive Validation

**Date:** 2026-12-01  
**Hardware / Driver:** NVIDIA GeForce GTX 1650 (Vulkan, `DiscreteGpu`, `max_texture_dimension_2d = 32768`), Intel Core i5-10300H, NixOS Wayland (`wayland-0`), `rustc 1.99.0`, `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19`, `wgpu 30.0.1`

---

## 1. Executive Summary

Phase D's standalone GPU texture path and selective mipmapping passed reliability, scheduling, independent `Lanczos3` quality, and Wayland lifecycle validation with **zero confirmed rendering defects** and **zero resource leaks**.

### Key Audit Outcomes
1. **Texture Lifecycle & Cache Invalidation:** Verified `WgpuAtlasTextures::remove` purges both `pending_uploads` and `pending_mipmaps` before recycling `AtlasTextureId`, `next_texture_generation` invalidates `WgpuRenderer`'s `atlas_texture_bind_groups`, and `BindGroupCache` in `fast/bind_groups.rs` keys by `wgpu::TextureView` identity.
2. **Benchmark Methodology Corrected:** Replaced `phase_d_gpu_bench.rs`'s 2×2-biased `area_reference` and global SSIM with an **independent `image::imageops::Lanczos3` reference**, **standard 8×8 local-windowed SSIM**, and **per-pattern breakdown** (1px screentone, 25% dot, thin line art, small text, grayscale scan, color panel).
3. **Large-Texture Scheduling (`6144²` & `8192²`) Clarified:** Separating CPU submit from GPU wait proved `WgpuAtlas::before_frame()` takes only **`0.34–0.43 ms` CPU** across `2048²–8192²`; no deferred mipmap scheduler or background thread is needed.
4. **Stress & Recovery Tests Added:** Added 3 GPU atlas recovery tests in `vendor/gpui-fast-wgpu/src/wgpu_atlas.rs` and 1 multi-mode interactive workflow + VRAM-budget pressure test in `src/tests.rs`.

---

## 2. Independent `Lanczos3` Quality & Scheduling Measurements

### 2.1 Large-Texture Scheduling Breakdown (`phase_d_gpu_bench --release`)
| Resolution | `create_texture` | `write_texture` CPU / Wait | `before_frame` Mip CPU Submit / GPU Wait | First Frame CPU (`gpu`) |
|---|---|---|---|---|
| `2048 × 2048` | `0.02 ms` | `3.32 ms` / `0.58 ms` | `0.43 ms` / `0.70 ms` | `6.06 ms` (`6.23 ms`) |
| `4096 × 4096` | `0.03 ms` | `13.00 ms` / `2.03 ms` | `0.35 ms` / `2.38 ms` | `0.07 ms` (`0.19 ms`) |
| `6144 × 6144` | `3.56 ms` | `33.01 ms` / `5.95 ms` | `0.39 ms` / `6.69 ms` | `0.09 ms` (`0.68 ms`) |
| `8192 × 8192` | `3.79 ms` | `79.82 ms` / `52.77 ms` | `0.34 ms` / `52.26 ms` | `0.17 ms` (`0.34 ms`) |

### 2.2 Independent `Lanczos3` Reference & 8×8 Local SSIM (`1536×2304` Composite Manga Page)
- **Fit (`38%`):** `Linear(mip=1)` `17.81 dB` / `SSIM 0.6126` -> **`Mip+Trilinear` `26.57 dB` (`+8.76 dB`) / `SSIM 0.9657`**
- **`33%` Overall:** `Linear(mip=1)` `17.39 dB` / `SSIM 0.6285` -> **`Mip+Trilinear` `26.59 dB` (`+9.20 dB`) / `SSIM 0.9629`**
  - `1px Screentone`: `16.69 dB / 0.1845` -> **`53.20 dB / 0.9999`**
  - `25% Dot Pattern`: `14.20 dB / 0.0484` -> **`49.00 dB / 0.9983`**
  - `Thin Line Art`: `17.66 dB / 0.8477` -> **`21.68 dB / 0.8937`**
  - `Small Text`: `15.17 dB / 0.7331` -> **`22.21 dB / 0.8946`**
  - `Grayscale Scan`: `35.62 dB / 0.9510` -> **`45.42 dB / 0.9958`**
  - `Color Panel`: `26.50 dB / 0.9727` -> **`35.02 dB / 0.9953`**
- **`25%`:** `22.50 dB` / `SSIM 0.9321` -> **`31.78 dB` / `SSIM 0.9853`**
- **`50%`, `100%`, `200%`:** Identical (`29.13 dB`, `99.99 dB`, `46.25 dB` vs `Lanczos3`/`Triangle`).

---

## 3. Validation, Unverified Behavior & Remaining Risks

- `cargo fmt --all -- --check`, `cargo check --all-targets --all-features`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build --release`: **exit 0**
- `cargo test --all-targets`: **513 passed, 0 failed** (`223` lib + `290` bin; `19` ignored benchmarks; `532` total).
- **Unverified:** Automated external Wayland GUI input (`wtype`/`ydotool` absent), compositor screenshot capture (`grim` absent), and live per-process driver VRAM telemetry remain **UNVERIFIED**.
- **Remaining Risk:** `queue.write_texture` for `8192×8192` (`256 MiB`) still takes `~80 ms` CPU staging copy on the UI thread (though Yomu caps reader textures at `MAX_READER_TEXTURE_DIM = 6144`, where `write_texture` is `~33 ms` and normal `Tier 2048` is `~3 ms`).
