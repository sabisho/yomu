# Yomu — GPU Texture Reliability & Lifecycle Audit Report (Phase D.1)

**Date:** 2026-12-01  
**Audited Code:** [`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs), [`wgpu_renderer.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_renderer.rs), [`fast/frame.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/fast/frame.rs), [`fast/bind_groups.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/fast/bind_groups.rs), [`src/pagecache.rs`](file:///home/sabisho/Projects/yomu/src/pagecache.rs), [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)

---

## 1. Lifecycle & Invariant Verification

| Check | Result | Mechanism Verified |
|---|---|---|
| **Standalone Ownership & Destruction** | **Verified** | Each standalone `Polychrome` page owns a dedicated `WgpuAtlasTexture` (`live_atlas_keys = 1`); `window.drop_image()` -> `remove()` drops `wgpu::Texture` & `TextureView` immediately. |
| **Bind-Group Cache Invalidation** | **Verified** | `WgpuRenderer` checks `texture_generation` per `AtlasTextureId`; `fast::BindGroupCache` keys by `wgpu::TextureView` identity (`KEEP_FRAMES = 2`). |
| **Pending Mipmap Cancellation** | **Verified** | `WgpuAtlasTextures::remove` purges both `pending_uploads` and `pending_mipmaps` for the removed `texture.id`; `before_frame()` skips missing IDs safely. |
| **Device-Loss Recovery** | **Verified** | `WgpuAtlas::handle_device_lost` clears `storage`, `pending_uploads`, `pending_mipmaps`, and recreates `MipmapGenerator`; `RenderImage` CPU backing lazily recreates standalone textures on the next frame. |
| **Unsupported Format Fallback** | **Verified** | `MipmapGenerator::new` returns `None` outside `Bgra8Unorm | Rgba8Unorm | Bgra8UnormSrgb | Rgba8UnormSrgb`, falling back cleanly to `mip_level_count = 1` + `atlas_sampler`. |
| **Alpha, UV, Clipping, Transforms** | **Verified** | Reuses `PolychromeSprite` + `fs_poly_sprite` (`bounds`, `content_mask`, `corner_radii`, `opacity`, `tile_position`); `MipmapGenerator` writes all 4 channels (`ColorWrites::ALL`, `blend: None`). |
| **Phase C Single-Copy Preservation** | **Verified** | `Bgra8Unorm`/`R8Unorm` still write borrowed `&[u8]` directly to `queue.write_texture` (`0` `PendingUpload` allocations). |

---

## 2. Stress & Recovery Regression Tests Added

1. `standalone_remove_while_mipmaps_pending_cleans_up_and_before_frame_survives` (`wgpu_atlas.rs`)
2. `standalone_unsupported_format_falls_back_to_non_mipmapped` (`wgpu_atlas.rs`)
3. `standalone_device_loss_clears_pending_mipmaps_and_recreates` (`wgpu_atlas.rs`)
4. `test_phase_d1_interactive_workflows_and_budget_pressure` (`src/tests.rs`)
