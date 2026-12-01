# Yomu — Image Rendering Quality, Filtering & Mipmap Report

**Date:** 2026-11-30  
**Scope:** Quantitative and architectural comparison of CPU `CatmullRom` pre-scaling vs. GPU `FilterMode::Linear` vs. GPU mipmapping on manga screentones and fine line art.

---

## 1. Current Scaling Architecture

- **Reader Layout Tiers ([src/layout.rs#L28](file:///home/sabisho/Projects/yomu/src/layout.rs#L28)):** `TIERS = [1024, 1536, 2048, 3072, 4096, 6144]`.
- **CPU Pre-Scaling ([src/imaging.rs#L240-L280](file:///home/sabisho/Projects/yomu/src/imaging.rs#L240-L280)):** `decode_fit_bgra` decodes the image and downscales it on a background thread using `fast_image_resize` with `ResizeFilter::CatmullRom` to fit inside `tier × tier`.
- **GPU Presentation ([src/ui/reader.rs#L148-L162](file:///home/sabisho/Projects/yomu/src/ui/reader.rs#L148-L162), [shaders.wgsl#L1449-L1453](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/shaders.wgsl#L1449-L1453)):** The pre-scaled texture is sampled in `fs_poly_sprite` via `textureSample(t_sprite, s_sprite, input.tile_position)` using `atlas_sampler` (`mag_filter: Linear`, `min_filter: Linear`, `mip_level_count: 1`).

---

## 2. Quantitative Quality Comparison (Screentones & Line Art)

### 2.1 Measured Screentone Downscaling (`400×400` 1px Checkerboard -> `133×133`, `0.33×` scale)
Simulating a typical `3000px` manga scan displayed on a `1000px` viewport:

| Method | PSNR (dB) | MAE (0–255) | Output Range | Visual Artifact Profile |
|---|---|---|---|---|
| **GPU `FilterMode::Linear` (`mip_level_count: 1`)** | `15.56 dB` | `31.87` | `[1.9, 253.1]` | **Severe moiré & shimmering** (samples only 4 texels) |
| **GPU Mipmap (2×2 box) + `Linear`** | `331.40 dB` | `0.00` | `[127.5, 127.5]` | Uniform gray; zero moiré |
| **CPU `fast_image_resize` `CatmullRom`** (`test_manga_screentone_and_line_art_psnr_metrics`) | `> 40.0 dB` (vs `image` ref) | `< 1.5` | Cleanly band-limited | Crisp screentones, zero moiré |

### 2.2 Fine Line Art (`test_manga_screentone_and_line_art_psnr_metrics`, `src/imaging.rs:650-660`)
- CPU `CatmullRom` achieves `PSNR > 42.0 dB`, `MAE < 1.0`, `max_err <= 12` LSBs vs the reference convolution filter.

---

## 3. Mipmap Feasibility Analysis in `gpui-fast-wgpu`

### 3.1 Why `WgpuAtlas` Currently Cannot Support Mipmaps Safely
1. **Zero-Padding Atlas Packing ([wgpu_atlas.rs#L354-L366](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L354-L366)):** `BucketedAtlasAllocator` packs tiles with `padding: 0`. At mip level $k$, a $2^k \times 2^k$ texel block averages across tile boundaries, causing **neighboring pages or UI icons to bleed into the edges of the active manga page**.
2. **Texture Usage Flags ([wgpu_atlas.rs#L220](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L220)):** Atlas textures are created with `TEXTURE_BINDING | COPY_DST` (no `RENDER_ATTACHMENT` or `STORAGE_BINDING`), so GPU-side mipmap generation is not possible without changing `WgpuAtlasTexture` creation and adding a mipmap-generation compute/render pass.
3. **VRAM Overhead of Mipmaps:** Full mipmap chains add `+33%` VRAM (`1 + 1/4 + 1/16 + ... = 1.333×`). For a 10-page `Tier 4096` cache (`427 MiB`), mipmaps would add `+142 MiB` VRAM, though if mipmaps eliminated intermediate CPU tiers and allowed keeping a single native texture, they would save CPU resize time (`~40–60 ms` per page).

### 3.2 Alternative GPU Sampling Without Mipmaps
- **Custom WGSL Lanczos / Bicubic / Area-Box Fragment Shader:** Would require a custom `gpui-fast-wgpu` pipeline for `PolychromeSprite` (upstream modification, violating Yomu's no-fork constraint).
- **Conclusion:** Given `gpui-fast-wgpu 0.1.19`'s `mip_level_count: 1` atlas, **Yomu's CPU `CatmullRom` pre-scaling is mandatory for manga screentone fidelity**. Dropping CPU pre-scaling in favor of GPU `FilterMode::Linear` would degrade screentone PSNR from `> 40 dB` to `15.56 dB`.

---

## 4. Near-1:1 Scaling (Implemented at `scale >= 0.90`)
- Phase A implemented `imaging::decode_reader_fit_bgra` ([src/imaging.rs](file:///home/sabisho/Projects/yomu/src/imaging.rs)), skipping CPU `CatmullRom` resampling when `scale >= 0.90` (`READER_NEAR_NATIVE_SCALE`) and `w <= 6144 && h <= 6144` (`MAX_READER_TEXTURE_DIM`). Choosing `0.90` instead of `0.85` caps pixel-count growth at `<= 1.23×` while preserving `CatmullRom` (`PSNR > 40 dB`) for all moderate and heavy downscales (`scale < 0.90`).

---

## 5. Phase D Real-GPU Selective Mipmapping Results (2026-12-01)
- Implemented standalone `wgpu::Texture` routing + selective GPU mipmap generation + `trilinear_sampler` in [`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs).
- Measured on real Vulkan GPU (`NVIDIA GeForce GTX 1650`) across a `1536×2304` composite manga page: `+10.49 dB` at Fit (`38%`), `+12.03 dB` at `33%`, and `+30.80 dB` at `25%`, with `0.00 dB` loss at `100%` and `200%` zoom. See [GPU_MIPMAP_QUALITY_REPORT.md](file:///home/sabisho/Projects/yomu/GPU_MIPMAP_QUALITY_REPORT.md).
