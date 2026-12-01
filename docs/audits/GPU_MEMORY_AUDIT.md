# Yomu — CPU & GPU Image Memory Audit

**Date:** 2026-11-30  
**Scope:** CPU RAM vs. GPU VRAM duplication, `RenderImage` lifetime, `WgpuAtlas` allocation/eviction, and memory budgets targeting 4 GB VRAM systems.

---

## 1. The Memory Duplication Problem

In `gpui-fast 0.1.19`, every decoded comic page (`Page`) and cover thumbnail (`BoundedCoverCache`) is held in **two places simultaneously** once painted:

1. **CPU RAM (`gpui_fast::RenderImage`, [assets.rs#L43-L49](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/assets.rs#L43-L49)):**
   - `RenderImage` stores `data: SmallVec<[Frame; 1]>`, where each `Frame` owns the full `image::RgbaImage` (`width * height * 4` bytes).
   - `Reader.images` ([src/ui/reader_state.rs#L108](file:///home/sabisho/Projects/yomu/src/ui/reader_state.rs#L108)) holds `Arc<RenderImage>` for the current page + prefetch/keep window (`PREFETCH_AHEAD = 5`, `KEEP_BEHIND = 4` -> up to 10 pages in single-page mode, or viewport + 3 in continuous mode).
   - **Critical Finding:** `RenderImage` **never** releases `data` after `WgpuAtlas` uploads it to the GPU.
2. **GPU VRAM (`gpui-fast-wgpu::WgpuAtlasTexture`, [wgpu_atlas.rs#L209-L242](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_atlas.rs#L209-L242)):**
   - On the first `paint_image` call, `WgpuAtlas` allocates a tile in `BucketedAtlasAllocator` inside a `wgpu::Texture` (`Bgra8Unorm`) and uploads a copy to VRAM.
   - Only pages that are actually **painted** occupy VRAM (prefetched pages not yet drawn stay in CPU RAM only until painted).
   - Once painted, both CPU RAM and GPU VRAM hold `w * h * 4` bytes until `window.drop_image()` is called.
3. **Transient UI-Thread Upload Copy (`wgpu_atlas.rs#L261-L270`):**
   - `WgpuAtlasTextures::upload_texture` calls `swizzle_upload_data`, allocating a transient `PendingUpload.data: Vec<u8>` (`bytes.to_vec()`) on the UI thread before `queue.write_texture` copies it to a Vulkan staging buffer.

---

## 2. Quantitative Memory Footprint by Workload

### 2.1 Per-Page Texture Sizes (`BGRA8 = 4 bytes/pixel`)
| Decode Tier | Typical 2:3 Manga Dimensions | CPU `RenderImage` | GPU `WgpuAtlas` (once painted) | Transient Upload Copy |
|---|---|---|---|---|
| **Tier 1024** | `683 × 1024` | `2.67 MiB` | `2.67 MiB` | `2.67 MiB` |
| **Tier 2048** | `1365 × 2048` | `10.67 MiB` | `10.67 MiB` | `10.67 MiB` |
| **Tier 3072** | `2048 × 3072` | `24.00 MiB` | `24.00 MiB` | `24.00 MiB` |
| **Tier 4096** | `2731 × 4096` | `42.67 MiB` | `42.67 MiB` | `42.67 MiB` |
| **Tier 6144** (4K/8K zoomed) | `4096 × 6144` | `96.00 MiB` | `96.00 MiB` | `96.00 MiB` |

### 2.2 Cache Residency & Peak Memory Analysis
1. **Active Reader (`Reader.images`):**
   - Typical 10-page keep window at Tier 2048: `~107 MiB` CPU RAM; if user flips through all 10 pages, `~107 MiB` VRAM (before eviction).
   - Zoomed-in 10-page window at Tier 4096: `~427 MiB` CPU RAM + up to `~427 MiB` VRAM.
   - `pagecache::system_memory_budget()` ([src/pagecache.rs#L402-L428](file:///home/sabisho/Projects/yomu/src/pagecache.rs#L402-L428)) computes `1/8th` of host RAM clamped to `[512 MiB, 3.0 GiB]` (`~1.93 GiB` on 16 GiB host). On a **4 GB VRAM GPU**, allowing 1.93 GiB of `RenderImage`s (if all painted) could consume nearly **50% of total VRAM** before `plan_eviction_with_keep` evicts!
2. **Cover Cache (`BoundedCoverCache`, [src/ui/cover_cache.rs#L15-L20](file:///home/sabisho/Projects/yomu/src/ui/cover_cache.rs#L15-L20)):**
   - Phase 4 reduced this from `256` entries (`~240 MiB`) to **`128` entries / `96 MiB` byte cap**.
   - **Gap:** When opening the Reader, `Yomu.cover_cache` is **NOT** cleared (`cleanup_current_reader` does not touch `cover_cache`). Thus up to `96 MiB` of library cover textures remain in **both CPU RAM and GPU VRAM** throughout the entire reading session!
3. **Atlas Fragmentation (`wgpu_atlas.rs#L141-L160`):**
   - `WgpuAtlasTextures::remove` only frees a `WgpuAtlasTexture` when `live_atlas_keys == 0`. If a small UI icon or cover tile is packed into the same `WgpuAtlasTexture` as a large `2048×3072` comic page, the entire backing `wgpu::Texture` remains in VRAM until *all* tiles in that texture are evicted.

---

## 3. Why CPU Buffers Cannot Be Trivially Dropped in Yomu

- `gpui-fast::RenderImage` has private field `data: SmallVec<[Frame; 1]>` ([assets.rs#L48](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-0.1.19/src/assets.rs#L48)) and is used by `WgpuAtlas::get_or_insert_with` on cache miss or GPU device-lost recovery (`WgpuAtlas::handle_device_lost` clears all GPU textures and relies on `RenderImage` still having `as_bytes()` to re-upload!).
- Therefore, Yomu **cannot** drop `RenderImage`'s CPU buffer without upstream `gpui-fast` support (e.g. a disk/re-decode callback or `ImageSource` lazy re-materialization on device lost).

---

## 4. Recommendations for 4 GB VRAM & Minimal RAM

1. **Separate & Cap Reader VRAM/RAM Budget (`src/pagecache.rs`):** **Implemented (`reader_texture_budget()`):** `[384 MiB, 768 MiB]` (`system_memory_budget() / 2`), bounding combined CPU+VRAM residency on 4 GB VRAM GPUs without affecting normal 10-page reading (`112–447 MiB`).
2. **Trim `BoundedCoverCache` on Reader Open (`src/app/reader_controller.rs::open_book`):** **Implemented (`trim_for_reader(32, 24 MiB)`):** Frees up to `72 MiB` CPU + `72 MiB` VRAM on large libraries while keeping the 32 most recently used covers hot so returning to the library is instant.
3. **Upstream `gpui-fast-wgpu` Optimization (Implemented in Phase C & D):** [`WgpuAtlasTextures::upload_texture`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs#L261-L308) writes borrowed `&[u8]` directly to `queue.write_texture` for non-`Rgba8Unorm` formats (`Bgra8Unorm`/`R8Unorm`). In Phase D, `WgpuAtlasTextures` routes `Polychrome` pages (`max >= 1024 || area >= 786_432`) to standalone textures with selective GPU mipmaps (`+33.3%` VRAM), while `pagecache::estimated_gpu_texture_bytes` and `reader_vram_budget()` separate GPU VRAM eviction accounting from `system_memory_budget()`.
