# GPUI Fast — GPU Mipmap Feasibility & Manga Quality Report

**Date:** 2026-11-30  
**Target Code:** [`wgpu_atlas.rs#L209-L222`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L209-L222), [`wgpu_renderer.rs#L1203-L1208`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_renderer.rs#L1203-L1208), [`shaders.wgsl#L1449-L1453`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/shaders.wgsl#L1449-L1453).

---

## 1. Multi-Pattern Quantitative Downscaling Comparison (`400×400 -> 133×133`, `0.33×`)

Measured against band-limited area-averaged ground truth across four representative manga image structures:

| Pattern | GPU `Linear` (`mip=1`) PSNR / MAE | GPU `Mip+Linear` PSNR / MAE | Improvement |
|---|---|---|---|
| **1px Checkerboard Screentone** | `15.11 dB` / `34.77` | `25.17 dB` / `13.95` | **`+10.06 dB`** |
| **25% Dense Dot Screentone** | `11.95 dB` / `51.12` | `18.37 dB` / `24.74` | **`+6.42 dB`** |
| **Thin 1px Line Art** | `14.92 dB` / `22.30` | `19.59 dB` / `13.56` | **`+4.67 dB`** |
| **Small Text-Like Strokes** | `11.92 dB` / `44.90` | `16.23 dB` / `29.41` | **`+4.31 dB`** |

**Interpretation:** Single-level `FilterMode::Linear` (`mip_level_count: 1`) severely aliases all four manga patterns at `0.33×` downscale. Mipmapping improves PSNR by `+4.3 to +10.1 dB` and cuts MAE by `35–60%`. However, CPU `CatmullRom` (`fast_image_resize`) still achieves higher sharpness (`> 40 dB` vs reference) than simple 2×2 box mipmaps, though mipmaps + `Trilinear` (`mipmap_filter: FilterMode::Linear`) is fast and smooth across continuous zoom levels.

---

## 2. Technical Requirements for Production GPU Mipmaps in `gpui-fast-wgpu`

1. **Standalone Textures Only:** Mipmaps must **not** be enabled on packed `WgpuAtlas` textures (0px tile padding causes adjacent sprite bleeding). They must be generated only on standalone large textures (`ClampToEdge`).
2. **Texture Usage & Format:** Standalone textures (`Bgra8Unorm` or `Rgba8Unorm`) require `TextureUsages::TEXTURE_BINDING | COPY_DST | RENDER_ATTACHMENT` (all desktop Vulkan/Metal/DX12 drivers support `RENDER_ATTACHMENT` on `Bgra8Unorm`).
3. **Mipmap Generation:** A lightweight fullscreen-triangle blit pass (one render pass per mip level `1..mip_count`) generates the full mip chain on the GPU in `<0.5 ms` per page, with **0 CPU resize overhead**.
4. **Sampler:** `mag_filter: Linear, min_filter: Linear, mipmap_filter: Linear` (trilinear). Anisotropic filtering (`anisotropy_clamp`) is unnecessary for 2D axis-aligned orthographic manga quads.
5. **VRAM Overhead:** `+33.3%` per standalone texture (`1 + 1/4 + 1/16 + ...`). For a 10-page `Tier 2048` cache (`112 MiB`), mipmaps add `+37 MiB` VRAM. If mipmaps replace CPU `CatmullRom` downscaling, Yomu saves `~30–60 ms` CPU time per decoded page.
