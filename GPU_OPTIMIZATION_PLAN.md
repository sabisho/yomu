# Yomu — GPU & Image Rendering Optimization Plan

**Date:** 2026-11-30  
**Constraints:** Safe Rust 2024 (`#![forbid(unsafe_code)]`), official GPUI / GPUI Kit `0.11.0` APIs, no vendor/GPUI forks unless upstreamed, preserve screentone PSNR (`> 40 dB`), target 4 GB VRAM GPUs.

---

## Phase A: Yomu-Side GPU & Memory Optimizations (Immediate, Safe, Zero GPUI Fork)

### A1. Release `BoundedCoverCache` When Entering Reader (`src/app/reader_controller.rs::open_book`, `src/ui/cover_cache.rs`)
- **Status:** **Implemented (Lifecycle-Trimmed)** — Added `BoundedCoverCache::trim_for_reader(32, 24 * 1024 * 1024, window, cx)` on `open_book` instead of full clear, reclaiming up to `72 MiB` CPU + `72 MiB` VRAM while keeping the 32 most recently viewed covers hot for instant library return.

### A2. Tighter VRAM-Aware Reader Budget (`src/pagecache.rs::reader_texture_budget`)
- **Status:** **Implemented** — Added `reader_texture_budget()` (`system_memory_budget() / 2` clamped to `[384 MiB, 768 MiB]`) and wired it into `sync_reader` eviction, preserving `system_memory_budget()` (`1/8th` RAM, `[512 MiB, 3.0 GiB]`) for `DecodeAdmissionController` and existing invariants.

### A3. Near-1:1 Tier Resize Bypass (`src/app/reader_controller.rs`, `src/imaging.rs`)
- **Status:** **Implemented at `scale >= 0.90`** — Added `imaging::decode_reader_fit_bgra` (using `READER_NEAR_NATIVE_SCALE = 0.90`, tightened from `0.85` to limit pixel growth to `<= 1.23×` and preserve screentone quality) while keeping `decode_fit_bgra` strict.

### A4. Guard Oversized Images Against `WgpuAtlas` Panic (`src/imaging.rs`)
- **Status:** **Implemented** — `MAX_READER_TEXTURE_DIM = 6144` ensures `decode_reader_fit_bgra` never bypasses CPU downscaling for `> 6144px` images; verified on `4K (3840×2160)`, `8K (7680×4320)`, and `10K (10000×7000)` inputs.

---

## Phase B: Upstream `gpui-fast` / `gpui-fast-wgpu` Recommendations (Documented Separately; Requires Upstream Changes)

### B1. Eliminate Redundant `bytes.to_vec()` in `WgpuAtlasTextures::swizzle_upload_data` (`wgpu_atlas.rs:386-397`)
- **Status:** **Implemented in Phase C** via `[patch.crates-io]` -> `vendor/gpui-fast-wgpu` (`WgpuAtlasTextures::upload_texture` writes borrowed `&[u8]` directly to `self.queue.write_texture` for non-`Rgba8Unorm` formats, eliminating `PendingUpload` heap allocations and reducing CPU copies from 2 to 1; `wgpu::Queue::write_texture` still performs 1 internal staging copy). See [GPU_OPTIMIZATION_PHASE_C_REPORT.md](file:///home/sabisho/Projects/yomu/GPU_OPTIMIZATION_PHASE_C_REPORT.md).

### B2. Dedicated Standalone Mipmapped Textures for Large Images (`wgpu_atlas.rs`)
- **Status:** **Implemented in Phase D & Validated in Phase D.1** — `WgpuAtlasTextures` routes `Polychrome` pages (`max(w, h) >= 1024 || w * h >= 786_432`) to standalone `wgpu::Texture`s with selective GPU mipmap generation (`max >= 1024 && min >= 256`) and `trilinear_sampler` (`ClampToEdge`), freeing VRAM immediately on `drop_image` and eliminating screentone/text aliasing (`+8.76 to +9.28 dB` overall and up to `+36.5 dB` on 1px screentones vs independent `Lanczos3` reference). See [GPU_OPTIMIZATION_PHASE_D_REPORT.md](file:///home/sabisho/Projects/yomu/GPU_OPTIMIZATION_PHASE_D_REPORT.md) and [GPU_OPTIMIZATION_PHASE_D1_REPORT.md](file:///home/sabisho/Projects/yomu/GPU_OPTIMIZATION_PHASE_D1_REPORT.md).

### B3. Evictable / Re-materializable `RenderImage` Backing (`gpui-fast/src/assets.rs`)
- **Status (Phase E/F Classification: Acceptable Trade-Off / Deferred):** `RenderImage` retains CPU backing for `handle_device_lost` recovery; combined residency is safely bounded by `reader_vram_budget()` (`[384, 768] MiB`) and `BoundedCoverCache::trim_for_reader(32, 24 MiB)`. Phase F also confirmed CPU `CatmullRom` pre-scaling + GPU mipmaps remains superior to full-res + GPU mipmaps (`3.1×` lower RAM/VRAM). See [FINAL_GPU_RENDERING_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_GPU_RENDERING_REPORT.md) and [PHASE_F_IMAGE_QUALITY_REPORT.md](file:///home/sabisho/Projects/yomu/PHASE_F_IMAGE_QUALITY_REPORT.md).
