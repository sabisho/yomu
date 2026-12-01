# Yomu — Standalone GPU Page Texture Architecture

**Date:** 2026-12-01  
**Components:** [`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs), [`wgpu_renderer.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_renderer.rs), [`fast/frame.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/fast/frame.rs)

---

## 1. Dual-Path Routing Policy (`WgpuAtlasTextures::allocate`)

`WgpuAtlasTextures` routes `AtlasTextureKind` allocations across two paths without changing Yomu's `Arc<RenderImage>` / `img(...)` API:

| Path | Eligible Inputs | Backing `wgpu::Texture` | Mipmaps & Sampler | Reclamation |
|---|---|---|---|---|
| **Atlas Path** | `Monochrome`, `Subpixel`, and `Polychrome` with `max(w, h) < 1024 && w * h < 786_432` (icons, UI sprites, `400×600` covers) | Shared `BucketedAtlasAllocator` (`1024×1024`..`max_texture_dimension_2d`) | `mip_level_count: 1`, `atlas_sampler` (`Linear`, `mip: Nearest`) | Freed when all co-packed tiles are removed |
| **Standalone Path** | `Polychrome` with `max(w, h) >= 1024 \|\| w * h >= 786_432` (Tier `1024..6144` manga pages & wide spreads) | Dedicated `wgpu::Texture` of exact `(w, h)` dimensions (`is_standalone = true`) | Selective GPU mipmaps (`max >= 1024 && min >= 256`), `trilinear_sampler` (`ClampToEdge`) | Freed **immediately** on `window.drop_image()` (`live_atlas_keys == 0`) |

### Threshold Rationale
- Yomu's cover thumbnails are capped at `400 × 600` (`240,000 px`, `~0.92 MiB`), well below `786,432 px` (`3/4` of a `1024×1024` atlas), so library grids keep draw-call batching intact.
- Yomu's reader decode tiers start at `1024` (`[1024, 1536, 2048, 3072, 4096, 6144]`), so 100% of reader pages route to standalone textures with zero atlas pinning or tile-border bleeding.

---

## 2. Lifecycle, Ownership & Fallback Guarantees

- **Zero Backend Leakage:** `src/ui/reader.rs` and `src/app/reader_controller.rs` continue to pass `Arc<RenderImage>` to `img(...)` and `window.drop_image(...)`.
- **Upload & Mipmap Ordering:** `upload_texture` writes mip level `0` directly for `Bgra8Unorm`/`R8Unorm` (Phase C single-copy path) and queues `id` in `pending_mipmaps`; `before_frame()` (`flush_uploads()`) records all pending mipmap passes into one `wgpu::CommandEncoder` and submits once.
- **Cancellation & Eviction Safety:** Removing a tile via `WgpuAtlasTextures::remove` purges both `pending_uploads` and `pending_mipmaps` for that texture ID and drops the `wgpu::Texture` immediately.
- **Device-Loss Recovery:** `WgpuAtlas::handle_device_lost` clears all atlas and standalone textures and recreates `MipmapGenerator` for the new device; `RenderImage` CPU backing re-materializes standalone textures lazily on the next paint.
- **Backend Compatibility:** `MipmapGenerator::new` checks `Bgra8Unorm | Rgba8Unorm | Bgra8UnormSrgb | Rgba8UnormSrgb`; unsupported formats or backends fall back cleanly to `mip_level_count = 1` + `atlas_sampler`.
