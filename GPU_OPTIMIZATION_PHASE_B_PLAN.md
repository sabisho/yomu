# Yomu — GPU Optimization Phase B Master Plan

**Date:** 2026-11-30  
**Scope:** Evaluation of upstream `gpui-fast` / `gpui-fast-wgpu` improvements vs. Yomu-side improvements, prioritized by measured benefit, engineering risk, and maintenance cost.

---

## Category A — Safe Yomu-Side Improvements (Zero Upstream Fork)

1. **Pre-Sized / Direct Page Decode Pipeline (Already Completed in Phase A):**
   - `decode_reader_fit_bgra` (`scale >= 0.90` bypass), `BoundedCoverCache::trim_for_reader`, and `pagecache::reader_texture_budget()` (`[384 MiB, 768 MiB]`).
2. **Adaptive Pre-Upload Eviction on Rapid Zoom Changes (`src/app/reader_controller.rs::sync_reader`):**
   - When `zoom_tier` increases (user zooms in), evict lower-tier `Page`s immediately before scheduling higher-tier decodes so old and new tiers do not coexist in VRAM simultaneously.
   - *Benefit:* Prevents transient 2× VRAM spikes during zoom-in on 4 GB GPUs. *Complexity:* Low.

---

## Category B — Small, Targeted GPUI Fast Upstream Improvements (High ROI, Low Risk)

1. **Eliminate `bytes.to_vec()` in `WgpuAtlasTextures::swizzle_upload_data` (`gpui-fast-wgpu/src/wgpu_atlas.rs:261, 386`):**
   - **Patch Concept:** Store `Arc<RenderImage>` + `frame_index` in `PendingUpload` when `format == wgpu::TextureFormat::Bgra8Unorm`, and pass `image.as_bytes(frame_index)` directly to `queue.write_texture(...)` in `flush_uploads()`.
   - **Measured Savings:** Eliminates `11.2–54.0 MiB` UI-thread heap allocations and `0.8–23.4 ms` UI-thread `memcpy` spikes per page upload.
   - **Risk:** Very Low. Preserves deferred `before_frame` upload semantics and `wgpu` compatibility.

2. **Standalone Textures for Large `RenderImage`s (`gpui-fast-wgpu/src/wgpu_atlas.rs`, `fast/frame.rs`):**
   - **Patch Concept:** Route `RenderImage`s with `max(w, h) >= 512` to standalone `wgpu::Texture`s (reusing `polychrome_bind_group`'s non-atlas `TextureView` dispatch), freeing VRAM deterministically on `drop_image` without atlas fragmentation.
   - **Expected Savings:** Eliminates 64 MiB atlas pinning from mixed small/large tiles and enables safe GPU mipmaps.
   - **Risk:** Low–Medium.

3. **Optional GPU Mipmaps on Standalone Large Textures (`gpui-fast-wgpu/src/wgpu_atlas.rs`, `wgpu_renderer.rs`):**
   - **Patch Concept:** Add `mip_level_count` + `RENDER_ATTACHMENT` on standalone large textures and a tiny blit-chain mipmap generator + trilinear sampler (`mipmap_filter: FilterMode::Linear`).
   - **Expected Benefit:** `+4.3 to +10.1 dB` PSNR on downscaled screentones/line art without CPU `CatmullRom` (`~30–60 ms` CPU savings per page), at `+33%` VRAM cost.
   - **Risk:** Medium. Must still validate screentone sharpness visually against `CatmullRom`.

---

## Category C — Major Architectural Changes Probably Not Worth Maintaining

1. **Evictable `RenderImage` CPU Backing / Lazy Re-Decode Trait (`gpui-fast/src/assets.rs`):**
   - Requires changing `RenderImage` across all `gpui-fast` platforms (Vulkan, Metal, DX12, WebGPU) to support async/sync re-materialization on `handle_device_lost`, window recreation, and multi-window paint. High maintenance burden for a fork when `reader_texture_budget()` (`[384, 768] MiB`) already bounds CPU+VRAM safely on 4 GB+ systems.
2. **Custom `wgpu` Staging Ring Buffer (`StagingBelt` / `WriteOnlyBufferView`) Replacing `Queue::write_texture`:**
   - `wgpu-core 30.0.1` already manages an internal `StagingBelt` inside `Queue::write_texture` (`wgpu-core/src/device/queue.rs:853`). Reimplementing staging rings in `gpui-fast-wgpu` adds synchronization complexity with minimal gain over fixing `swizzle_upload_data`.
3. **Custom WGSL Lanczos/Bicubic Fragment Shader Pipeline:**
   - Adds 16-tap texture fetches per fragment and custom `RenderPipeline` state management for marginal gain over trilinear mipmaps or CPU `CatmullRom`.
