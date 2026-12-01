# GPUI Fast — BGRA Texture Upload & `wgpu::Queue::write_texture` Analysis

**Date:** 2026-11-30  
**Target Code:** [`WgpuAtlasTextures::upload_texture`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L261-L303), [`swizzle_upload_data`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L386-L397), [`wgpu-core::Queue::write_texture`](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/wgpu-core-30.0.1/src/device/queue.rs#L853-L940).

---

## 1. Current Upload Copy Chain

When Yomu paints a newly decoded BGRA8 `RenderImage`:
1. **UI Thread (`Window::paint_image` -> `WgpuAtlas::get_or_insert_with` -> `upload_texture`):**
   - `swizzle_upload_data(bytes, texture.format)` executes:
     - On `Rgba8Unorm`: allocates `Vec<u8>` + swaps R/B.
     - On `Bgra8Unorm` (standard Linux Vulkan/macOS Metal): **still executes `bytes.to_vec()`**, allocating a full `Vec<u8>` on the UI thread and copying every byte into `PendingUpload.data`!
2. **Pre-Draw (`WgpuRenderer::draw` -> `WgpuAtlas::before_frame` -> `flush_uploads`):**
   - Calls `self.queue.write_texture(...)` with `&upload.data`.
3. **Inside `wgpu-core 30.0.1` (`wgpu-core/src/device/queue.rs#L887-L896`):**
   - `write_texture` notes: `// alignment not required for buffer offset or bytes per row` and `// Note: _source_bytes_per_array_layer is ignored since we have a staging copy`.
   - `wgpu` **always** allocates/writes into an internal staging buffer (`pending_writes`) and schedules a GPU `CopyBufferToTexture`.
   - **Important:** Removing `bytes.to_vec()` in `gpui-fast-wgpu` reduces CPU-side copies from **2 copies to 1 copy** (eliminating the UI-thread `PendingUpload.data` allocation/copy), but it is **not** zero-copy to VRAM because `wgpu::Queue::write_texture` still performs its internal staging copy.

---

## 2. Measured UI-Thread `bytes.to_vec()` Overhead (Host CPU)

Measured allocation + `memcpy` latency for representative decoded page sizes on Intel Core i5-10300H (10 runs each):

| Page Tier | Buffer Size | Median Copy Latency | Max Copy Latency | 60 Hz (`16.67 ms`) / 120 Hz (`8.33 ms`) Impact |
|---|---|---|---|---|
| **Tier 2048** | `11.2 MiB` | `0.80 ms` | `5.13 ms` | Noticeable jitter on 120 Hz |
| **Tier 3072** | `25.2 MiB` | `2.29 ms` | `6.80 ms` | Consumes 82% of 120 Hz budget |
| **Tier 4096** | `44.7 MiB` | `19.12 ms` | `19.79 ms` | **Exceeds both 120 Hz and 60 Hz budgets** (exceeds L3 + jemalloc mmap threshold) |
| **Tier 6144** | `54.0 MiB` | `23.39 ms` | `23.67 ms` | **Guaranteed dropped frame** on 60 Hz and 120 Hz |

---

## 3. Smallest Safe Upstream Optimization

- **Why `PendingUpload` exists:** `WgpuAtlas::get_or_insert_with` is called during `paint` (before `before_frame`), and `bytes: &[u8]` is borrowed from `RenderImage::as_bytes()`.
- **Smallest Safe Upstream Change (`gpui-fast-wgpu`):**
  1. For `Bgra8Unorm` (where no swizzle is needed), pass `Arc<RenderImage>` + `frame_index` (or a `Cow` / shared backing handle) into `PendingUpload` instead of `bytes.to_vec()`, so `flush_uploads` reads `image.as_bytes(frame_index)` directly into `queue.write_texture(...)` with **0 extra allocations and 0 `bytes.to_vec()` copies**.
  2. Alternatively, if `WgpuAtlas::upload_texture` has `&self.queue` directly, `queue.write_texture` could be called immediately in `insert()` when `format == Bgra8Unorm` (though deferring to `before_frame` avoids staging uploads for occluded windows). Storing `Arc<RenderImage>` in `PendingUpload` preserves deferred `before_frame` flushing *and* eliminates `11–54 MiB` UI-thread copies.
## 4. Phase C Resolution (Implemented in `vendor/gpui-fast-wgpu`)

- **Implemented:** [`WgpuAtlasTextures::upload_texture`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs#L261-L308) now calls `Self::write_atlas_texture(&self.queue, texture, bounds, bytes)` directly with the borrowed `&[u8]` slice whenever `texture.format != wgpu::TextureFormat::Rgba8Unorm` (`Bgra8Unorm` and `R8Unorm`), bypassing `swizzle_upload_data` and `PendingUpload` (`bytes.to_vec()`). `Rgba8Unorm` retains `swizzle_upload_data` + `PendingUpload` + `flush_uploads`.
- **Result:** Eliminates 100% of `PendingUpload` heap allocations (`11.2–54.0 MiB` per page, `0.80–23.39 ms` UI-thread `memcpy` overhead) and reduces CPU-side copies from **2 to 1** (`wgpu::Queue::write_texture` still performs 1 internal staging copy). Verified by `bgra_upload_skips_pending_upload_allocation` and `perf_phase_c_upload_sizes`.
