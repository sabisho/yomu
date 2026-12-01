# Yomu — Phase C Report: Targeted GPUI Fast GPU Upload Optimization

**Date:** 2026-12-01  
**Target Versions:** `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (vendored patch at `vendor/gpui-fast-wgpu`), `wgpu 30.0.1`, `rustc 1.99.0`  
**Constraint Compliance:** `#![forbid(unsafe_code)]` preserved; `RenderImage` CPU backing retained; no mipmaps or standalone textures implemented in Phase C.

---

## 1. Phase 0 — Dependency Maintenance Strategy

- **Chosen Approach:** `[patch.crates-io]` in [Cargo.toml](file:///home/sabisho/Projects/yomu/Cargo.toml#L91-L94) pointing `gpui-fast-wgpu` to `vendor/gpui-fast-wgpu` (matching the existing `gpui-component` and `unrar` vendor strategy).
- **Version Preservation:** `vendor/gpui-fast-wgpu/Cargo.toml` defines `gpui-fast-wgpu 0.1.19` with `gpui-fast ^0.1.19` and `wgpu 30.0.1` and zero workspace path dependencies. No files in `~/.cargo/registry` were modified, and `gpui-fast` / `wgpu` versions remain unchanged.

---

## 2. Phase 1 — Eliminate Redundant BGRA8 Upload Copies

### Root Cause
In upstream `gpui-fast-wgpu 0.1.19`, [`WgpuAtlasTextures::upload_texture`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs#L261-L308) always called `swizzle_upload_data(bytes, texture.format)` and pushed a `PendingUpload { data: Vec<u8>, ... }`, which executed `bytes.to_vec()` even for `Bgra8Unorm` and `R8Unorm` textures that need no channel swizzle.

### Implementation ([`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs#L261-L308))
- Factored `WgpuAtlasTextures::write_atlas_texture(queue, texture, bounds, data)` to share the `wgpu::Queue::write_texture` call between `upload_texture` and `flush_uploads`.
- Updated `WgpuAtlasTextures::upload_texture`:
  - When `texture.format != wgpu::TextureFormat::Rgba8Unorm` (e.g. `Bgra8Unorm` on Linux Vulkan / macOS Metal / Windows DX12, and `R8Unorm` glyph masks), calls `Self::write_atlas_texture(&self.queue, texture, bounds, bytes)` directly with the borrowed `&[u8]` slice.
  - When `texture.format == wgpu::TextureFormat::Rgba8Unorm`, preserves `swizzle_upload_data` + `PendingUpload` + `flush_uploads`.
- **Unit Test:** Added `bgra_upload_skips_pending_upload_allocation` in `vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`.

### Copy-Chain Accounting (Important Precision Note)
- **Before Phase C:** `RenderImage` BGRA8 slice -> `bytes.to_vec()` (`PendingUpload` heap allocation on UI thread) -> `wgpu::Queue::write_texture` internal staging copy (`pending_writes`) -> GPU `CopyBufferToTexture` (**2 CPU copies**).
- **After Phase C:** `RenderImage` BGRA8 slice -> `wgpu::Queue::write_texture` internal staging copy (`pending_writes`) -> GPU `CopyBufferToTexture` (**1 CPU copy**).
- This eliminates 100% of `PendingUpload` heap allocations and `bytes.to_vec()` copies on `Bgra8Unorm`/`R8Unorm`, while **not** claiming zero-copy to VRAM because `wgpu-core 30.0.1` (`wgpu-core/src/device/queue.rs:853-940`) still performs its own internal staging copy.

---

## 3. Phase 2 — Measured Upload & Frame Benchmarks (`--release`)

| Metric | Baseline (Pre-Phase C) | Phase C Measured (`--release`) | Notes |
|---|---|---|---|
| **UI-thread `bytes.to_vec()` (`2048` / `4096` / `6144`)** | `0.80 ms` (`11.2 MiB`) / `19.12 ms` (`44.7 MiB`) / `23.39 ms` (`54.0 MiB`) | **Eliminated (`0` `PendingUpload` allocs)** | `Bgra8Unorm` passes borrowed `&[u8]` directly to `queue.write_texture` |
| **`perf_phase_c_upload_sizes` (`2048×2048` `16 MiB`, `4096×4096` `64 MiB`, `6144×6144` `144 MiB`)** | N/A | **`0.000 ms` `drop_image` median** | Headless `TestAppContext` lifecycle verified for all 3 sizes |
| **`perf_frames_during_a_slide` (460 frames)** | Mean `0.46 ms`, Median `0.45 ms`, p95 `0.63 ms`, Max `0.81 ms` | **Mean `0.44 ms`, Median `0.44 ms`, p95 `0.49 ms`, Max `0.63 ms`** | Max frame time reduced by `22%` (`0.81 ms -> 0.63 ms`) |
| **`perf_end_to_end_page_pipeline` (`2400×3600` -> Tier 2048)** | `160.49 ms` | **`161.53 ms`** (`18.09 ms` inflate + `143.78 ms` decode/resize + `0.00 ms` `RenderImage`) | Within normal run-to-run variance |
| **`perf_stage5_deep_memory_and_ssd_io_audit` (100 cycles)** | `35.04 MB -> 35.97 MB` (`+0.93 MB`) | **`35.61 MB -> 36.47 MB` (`+0.87 MB` drift)** | `0` leaked FDs (`75 -> 75`), `0` leaked textures; Full App `119.83 -> 119.89 MB` |

---

## 4. Phase 3 — Zoom-Tier Upgrade Pre-Upload Eviction

- **Implementation ([`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L1301-L1395)):**
  - In `sync_reader`, when `prev.zoom_tier < sync_key.zoom_tier` (`zoomed_in`), non-visible cached pages with `page.tier < zoom_tier` are evicted immediately via `drop_evicted_page` before new high-tier pages upload.
  - Visible pages (`reader.page`, `active_spread`, or `visible_continuous`) remain cached until their higher-tier replacement arrives so no blank frames appear during zoom transitions.
- **Test:** Added `test_zoom_tier_upgrade_evicts_non_visible_lower_tier_pages` in [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L2454-L2544).

---

## 5. Phase 4 — Standalone Large-Page Texture Integration Notes (Design Only)

Not implemented in Phase C; documented for future Phase D work:
- **Current Path:** `Window::paint_image` (`gpui-fast-0.1.19/src/window.rs:5601`) routes all images through `self.sprite_atlas.get_or_insert_with(...)` into `PolychromeSprite`.
- **Extension Point Already Present in `gpui-fast-wgpu`:** `polychrome_bind_group` ([`vendor/gpui-fast-wgpu/src/fast/frame.rs#L1006-L1016`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/fast/frame.rs#L1006-L1016)) already checks `DynamicTextureId::from_atlas_texture_id(texture_id)` before falling back to `atlas_bind_group`.
- **Future Integration Path:** Large reader pages (`>= 512×512`) can be registered as standalone `DynamicTexture` / dedicated `wgpu::Texture` entries (with `DynamicTextureId` tagging and `drop_image` cleanup) without changing `Window::paint_image`'s `PolychromeSprite` draw path, avoiding atlas fragmentation and enabling optional GPU mipmap generation cleanly.

---

## 6. Phase 5 — Validation Matrix & Live Wayland Smoke Check

All validation checks passed inside `devenv shell` with exit code `0`:
- `cargo fmt --all -- --check`: **exit 0**
- `cargo check --all-targets --all-features`: **exit 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
- `cargo test --all-targets`: **512 passed, 0 failed** (`223` lib unit tests + `289` bin UI tests; `19` ignored benchmarks; `531` total)
- `cargo build --release`: **exit 0**
- **Live Wayland Smoke Test (`./target/release/yomu` on `wayland-0`):** Process alive at `t = 3 s` (`PID 12469`, `173,680 kB` / `169.6 MiB` RSS, `0` errors logged, clean `SIGTERM` exit).
- **Unverified Metrics:** Live per-process VRAM byte counters, physical Wayland compositor scanout jitter, and GPU-side `write_texture` microsecond timings remain **UNVERIFIED** (no `vulkaninfo`, GPU timestamp profiler, or VRAM telemetry hook in this environment).
