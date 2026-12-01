# GPUI Fast — `RenderImage` Memory Lifecycle & Device-Loss Audit

**Date:** 2026-11-30  
**Verified Dependency Versions (`Cargo.lock`):** `gpui-kit = 0.11.0`, `gpui-fast = 0.1.19`, `gpui-fast-wgpu = 0.1.19`, `wgpu = 30.0.1`, `etagere = 0.2.15`.

---

## 1. Complete `RenderImage` Ownership & Lifecycle Trace

1. **Construction (`src/app/reader_controller.rs::request_page`):**
   - Background task decodes BGRA pixels via `imaging::decode_reader_fit_bgra` and wraps them in `Arc<RenderImage::new(vec![Frame::new(decoded.image)])>`.
   - `RenderImage` ([gpui-fast-0.1.19/src/assets.rs#L43-L49](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/assets.rs#L43-L49)) owns `data: SmallVec<[Frame; 1]>` (private field) containing the full uncompressed `image::RgbaImage` (`width × height × 4` bytes).
2. **Handle Cloning & Repainting (`src/ui/reader.rs::page_layer`):**
   - `img(image.clone())` clones only the `Arc<RenderImage>` pointer (8 bytes).
   - `Window::paint_image` ([gpui-fast-0.1.19/src/window.rs#L5601-L5637](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/window.rs#L5601-L5637)) queries `self.sprite_atlas.get_or_insert_with(AtlasKey::Image(params), ...)`.
   - **Atlas Hit:** Returns the existing `AtlasTile` without touching `data.as_bytes()`.
   - **Atlas Miss (first paint, post-eviction, or post-device-lost):** Reads `data.as_bytes(frame_index)` and uploads into `WgpuAtlas`.
3. **Destruction & Eviction (`src/app/reader_controller.rs::sync_reader`, `src/main.rs::Yomu::render`):**
   - When a page leaves `Reader.images` or `Yomu.garbage` is drained, `window.drop_image(image)` ([window.rs#L5723-L5734](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/window.rs#L5723-L5734)) calls `sprite_atlas.remove(&params.into())`.
   - Dropping the last `Arc<RenderImage>` frees the CPU `Frame` buffer; `WgpuAtlas::remove` frees the GPU tile (and drops `wgpu::Texture` when `live_atlas_keys == 0`).
4. **Device-Loss Recovery (`gpui-fast-wgpu-0.1.19/src/wgpu_renderer.rs#L2251`, `wgpu_atlas.rs#L104-L112`):**
   - `WgpuAtlas::handle_device_lost` clears `storage` and `pending_uploads` completely.
   - On the next frame, `paint_image` hits an atlas miss and calls `data.as_bytes(frame_index)` on the surviving `Arc<RenderImage>` to re-upload the texture to the new `wgpu::Device`.

---

## 2. Why CPU Backing Data Is Retained & Architectural Comparison

| Architecture | CPU RAM (10× Tier 2048) | GPU VRAM (10× Tier 2048) | Device-Loss Recovery | Complexity / Risk |
|---|---|---|---|---|
| **A. Current (`RenderImage` retains `Frame`)** | `112 MiB` | `112 MiB` | Automatic (`paint_image` re-uploads) | Zero; works across windows & device loss |
| **B. Release CPU data immediately after upload** | `~0 MiB` | `112 MiB` | **BROKEN** (panics or blank page on device loss / multi-window) | Unacceptable risk |
| **C. Bounded CPU recovery cache / compressed backing** | `~10–25 MiB` (compressed JPEG/LZ4) or evicted | `112 MiB` | Safe (re-materializes on miss) | Medium upstream `gpui-fast` change |
| **D. Re-decode from disk/archive on device loss** | `~0 MiB` | `112 MiB` | Safe if `RenderImage` supports lazy `ImageSource` callback | High upstream `gpui-fast` API change |
| **E. Keep CPU backing only for UI/small assets; lazy re-decode for large pages** | `~0 MiB` for pages, `~5 MiB` for UI | `112 MiB` | Safe (Yomu already has `archive` + `imaging` re-decode) | Medium–High upstream `gpui-fast` trait change |

**Verdict:** Option **B** is unsafe because `WgpuAtlas::handle_device_lost` ([wgpu_atlas.rs#L104](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L104)), window recreation, and `WgpuAtlas` eviction all rely on `RenderImage::as_bytes()` surviving. Note that `gpui-fast`'s `DynamicTexture` ([gpui-fast-wgpu/src/fast/dynamic_textures.rs#L17-L20](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/fast/dynamic_textures.rs#L17-L20)) *also* retains a full CPU BGRA8 backing buffer for the exact same reason. Therefore, **E (lazy re-materialization callback on `RenderImage` or an evictable `ImageSource`)** is the only safe path to eliminate the 1:1 CPU+VRAM duplication.
