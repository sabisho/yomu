# Yomu — Final GPU Rendering & Quality Report (Phase E)

**Date:** 2026-12-01  
**GPU & Driver:** NVIDIA GeForce GTX 1650 (Vulkan, `max_texture_dimension_2d = 32768`), `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (vendored patch), `wgpu 30.0.1`

---

## 1. GPU Rendering Architecture Summary

- **Dual-Path Texture Routing (`WgpuAtlasTextures`):**
  - **Atlas Path:** `Monochrome`, `Subpixel`, and `Polychrome` images with `max(w, h) < 1024 && w * h < 786_432` (icons, UI sprites, `400×600` covers) remain packed in shared `WgpuAtlas` textures (`mip_level_count: 1`, `atlas_sampler`) for draw-call batching.
  - **Standalone Path:** `Polychrome` pages with `max(w, h) >= 1024 || w * h >= 786_432` allocate dedicated `wgpu::Texture`s of exact dimensions (`standalone_page`), freeing VRAM immediately on `window.drop_image()`.
- **Single-Copy BGRA8/R8 Upload (Phase C):** Non-`Rgba8Unorm` textures pass borrowed `&[u8]` directly to `wgpu::Queue::write_texture`, eliminating `11–144 MiB` UI-thread `PendingUpload` allocations (reducing CPU copies from 2 to 1; `wgpu` still performs 1 internal staging copy).
- **Selective GPU Mipmaps & Trilinear Sampling (Phase D):** Standalone pages with `max(w, h) >= 1024 && min(w, h) >= 256` on supported formats generate GPU mipmaps inside `before_frame()` (`0.34–0.43 ms` CPU encode+submit) and bind `trilinear_sampler` (`ClampToEdge`).

---

## 2. Measured GPU Scheduling & Quality (`phase_d_gpu_bench --release`)

### 2.1 Large-Texture Scheduling Breakdown
| Size | `create_texture` | `write_texture` CPU / Wait | `before_frame` Mip CPU Submit / GPU Wait | First Frame CPU (`gpu`) |
|---|---|---|---|---|
| `2048 × 2048` | `0.02 ms` | `3.32 ms` / `0.58 ms` | `0.43 ms` / `0.70 ms` | `6.06 ms` (`6.23 ms`) |
| `4096 × 4096` | `0.03 ms` | `13.00 ms` / `2.03 ms` | `0.35 ms` / `2.38 ms` | `0.07 ms` (`0.19 ms`) |
| `6144 × 6144` | `3.56 ms` | `33.01 ms` / `5.95 ms` | `0.39 ms` / `6.69 ms` | `0.09 ms` (`0.68 ms`) |
| `8192 × 8192` | `3.79 ms` | `79.82 ms` / `52.77 ms` | `0.34 ms` / `52.26 ms` | `0.17 ms` (`0.34 ms`) |

*Note:* CPU submission (`0.34–0.43 ms`) is non-blocking; GPU completion time is dominated by `write_texture` DMA at `8192²`.

### 2.2 Independent `Lanczos3` Quality & 8×8 Local SSIM (`1536×2304` Composite Manga Page)
- **Fit (`38%`):** `17.81 dB` / `SSIM 0.6126` -> **`26.57 dB` (`+8.76 dB`) / `SSIM 0.9657`**
- **`33%`:** `17.39 dB` / `SSIM 0.6285` -> **`26.59 dB` (`+9.20 dB`) / `SSIM 0.9629`** (`1px Screentone` `+36.51 dB`, `25% Dot` `+34.80 dB`, `Small Text` `+7.04 dB`)
- **`25%`:** `22.50 dB` / `SSIM 0.9321` -> **`31.78 dB` (`+9.28 dB`) / `SSIM 0.9853`**
- **`50%`, `100%`, `200%`:** Identical (`29.13 dB`, `99.99 dB`, `46.25 dB`).
