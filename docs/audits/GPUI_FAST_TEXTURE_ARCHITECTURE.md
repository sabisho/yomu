# GPUI Fast — Texture Architecture Comparison (Atlas vs. Standalone)

**Date:** 2026-11-30  
**Target Code:** [`WgpuAtlasTextures`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L129-L384), [`WgpuDynamicTextures`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/fast/dynamic_textures.rs#L526-L620), [`polychrome_bind_group`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/fast/frame.rs#L1006-L1016).

---

## 1. Current Atlas Architecture Limitations for Manga Pages

`WgpuAtlas` packs all `Polychrome` images (UI icons, library covers, and full-resolution manga pages) into shared `WgpuAtlasTexture`s via `etagere::BucketedAtlasAllocator`:
1. **Zero Tile Padding (`padding: 0`):** Neighboring tiles touch directly, making mipmapping unsafe due to texel bleeding across tile borders.
2. **VRAM Fragmentation & Delayed Reclamation (`wgpu_atlas.rs#L141-L160`):** `WgpuAtlasTextures::remove` only frees the backing `wgpu::Texture` when `live_atlas_keys == 0`. If a single small UI icon or cover shares a `4096×4096` (`64 MiB`) atlas texture with an evicted manga page, all `64 MiB` of VRAM remains pinned until that icon is also dropped.
3. **Fixed `mip_level_count: 1` (`wgpu_atlas.rs#L216`):** Prevents hardware mipmapped downsampling.

---

## 2. Comparison of Texture Architectures

| Criterion | Shared `WgpuAtlas` (Current) | Standalone `wgpu::Texture` for Large Pages (`>= 512px`) | `wgpu` Texture Arrays (`D2Array`) |
|---|---|---|---|
| **Allocation Overhead** | Low for icons; creates full-size texture for large pages anyway | 1 `create_texture` per large page (only on decode) | Requires uniform dimensions (unsuitable for mixed aspect ratios) |
| **VRAM Fragmentation** | **High** (small tiles can pin 64 MiB atlas textures) | **Zero** (each page freed immediately on `drop_image`) | High (wasted padding to max dimensions) |
| **Mipmap Safety** | **Unsafe** without per-tile padding | **100% Safe** (`ClampToEdge`, isolated texture) | Safe, but fixed size |
| **Draw Batching** | Batches sprites sharing an atlas texture | 1 bind group per visible page (only 1–4 pages visible!) | 1 bind group, wasted VRAM |
| **Pipeline Complexity** | Existing `fs_poly_sprite` | Reuses existing `fs_poly_sprite` (`polychrome_bind_group` already supports non-atlas `TextureView`s!) | Requires new shader/array index |

---

## 3. Recommendation

Keep small UI sprites, icons, and cover thumbnails in `WgpuAtlas`, and route **large `RenderImage`s (e.g. `max(w, h) >= 512`)** in upstream `gpui-fast-wgpu` to **standalone `wgpu::Texture`s** (analogous to how `polychrome_bind_group` already resolves `DynamicTextureId` outside `WgpuAtlas`). Because a manga reader only draws 1–4 pages per frame, 1–4 bind-group switches per frame has negligible GPU cost while completely eliminating atlas fragmentation and enabling safe mipmapping.
