# Yomu — GPU Rendering & Hardware Acceleration Audit Report

**Date:** 2026-11-30  
**Scope:** Strictly read-only investigation of Yomu's complete GPU rendering pipeline, `gpui-fast` (`0.1.19`), `gpui-fast-wgpu` (`0.1.19`), `wgpu` (`30.0.1`), adapter selection, Wayland presentation, and CPU/GPU workload distribution.

---

## 1. Exact Dependency & Backend Stack

- **Yomu:** Rust 2024, `#![forbid(unsafe_code)]`, `gpui-kit = "=0.11.0"` with `features = ["component", "assets", "gpui-fast"]` ([Cargo.toml](file:///home/sabisho/Projects/yomu/Cargo.toml#L28)).
- **GPUI Runtime:** `gpui-fast = 0.1.19`, `gpui-fast-wgpu = 0.1.19`, `gpui-fast-linux = 0.1.19`, `gpui-fast-platform = 0.1.19`.
- **Graphics API:** `wgpu = 30.0.1` (`naga = 30.0.2`, `ash = 0.38.0+1.3.281` Vulkan).

---

## 2. End-to-End Image Lifecycle Trace

```text
1. Disk / Archive (src/archive.rs)
   ZIP/CBZ (zip 9.8.2) | RAR/CBR (RarSession + unrar 0.5.8) | Folder
   -> Vec<u8> compressed image bytes (background executor)
2. Image Decoder & Resizer (src/imaging.rs::decode_fit_bgra)
   JPEG (zune-jpeg 0.5.15, BGRA/Luma) | PNG/WebP/GIF (image 0.25.10)
   -> CPU SIMD downscale to tier (fast_image_resize 6.2.0, CatmullRom)
   -> Vec<u8> BGRA8 -> image::RgbaImage
3. GPUI Image Representation (src/app/reader_controller.rs::request_page)
   -> Arc<RenderImage::new(vec![Frame::new(decoded.image)])>
   (Retains full BGRA buffer in CPU RAM inside gpui-fast/src/assets.rs::RenderImage)
4. Scene Paint & Atlas Allocation (src/ui/reader.rs::page_layer -> gpui-fast/src/window.rs::paint_image)
   -> WgpuAtlas::get_or_insert_with(AtlasKey::Image(RenderImageParams), ...)
   -> BucketedAtlasAllocator (etagere) allocates tile in WgpuAtlasTexture
   -> WgpuAtlasTextures::upload_texture -> swizzle_upload_data() [FULL CPU MEMCPY -> PendingUpload.data]
   -> Emits PolychromeSprite primitive into Frame::scene
5. GPU Upload & Draw (gpui-fast-wgpu/src/wgpu_atlas.rs::before_frame & shaders.wgsl::fs_poly_sprite)
   -> queue.write_texture(...) uploads PendingUpload.data into wgpu::Texture (Bgra8Unorm, mip_level_count: 1)
   -> Vertex/Fragment shader samples t_sprite with atlas_sampler (FilterMode::Linear)
   -> Alpha-blends onto swapchain surface (PresentMode::Fifo VSync)
6. Eviction & Release (src/app/reader_controller.rs::sync_reader, src/main.rs::Yomu::render)
   -> window.drop_image(image) -> WgpuAtlas::remove -> decrements live_atlas_keys; drops wgpu::Texture when 0
```

---

## 3. GPU Backend, Adapter Selection & Hybrid GPU Behavior

### 3.1 Adapter Selection (`gpui-fast-wgpu/src/wgpu_context.rs`)
- `WgpuContext::new_with_options` ([wgpu_context.rs#L156-L185](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_context.rs#L156-L185)) enumerates all `wgpu::Backends::all()` adapters and sorts them in `sort_adapters` ([wgpu_context.rs#L617-L660](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_context.rs#L617-L660)) by:
  1. `ZED_DEVICE_ID` environment variable override
  2. `CompositorGpuHint` match (the GPU driving the Wayland compositor)
  3. `DeviceType`: `DiscreteGpu > IntegratedGpu > Other > VirtualGpu > Cpu`
  4. `Backend`: `Vulkan / Metal / Dx12 > GL`
- Each candidate is tested with `try_adapter_with_surface` against the live Wayland `wgpu::Surface`.

### 3.2 Live Hardware Verification on Test Host
- **Host GPUs (`/sys/class/drm`):**
  - `card0` (`renderD129`): NVIDIA GeForce GTX 1650 (`0x10de:0x1f99`, `nvidia` driver `620.73.04`).
  - `card1` (`renderD128`): Intel UHD Graphics (`0x8086:0x9bc4`, `i915` driver, driving `eDP-1`).
- **Live Process `/proc/<pid>/maps` & `/proc/<pid>/fd` (`./target/release/yomu` on `wayland-0`):**
  - Mapped Vulkan/EGL/DRM libraries: `libvulkan_intel.so`, `libnvidia-glvkspirv.so.620.73.04`, `libnvidia-egl-wayland.so.1.1.24`, `libvulkan.so.1.4.357`.
  - Open hardware FDs: `/dev/nvidia0`, `/dev/nvidiactl`, `/dev/nvidia-modeset`, `/dev/dri/renderD129` (NVIDIA), `/dev/dri/renderD128` (Intel), and `/dmabuf:` Wayland buffer handles.
  - **Verdict:** **Hardware GPU acceleration via Vulkan is active.** `libvulkan_lvp.so` (Lavapipe CPU fallback) is mapped only during ICD enumeration, not used for rendering. On this hybrid system, `wgpu` opens both DRM/NVIDIA devices during surface/compositor matching and presents over Wayland DMA-BUF.
- **Hybrid GPU Limitation:** GPUI (`gpui-fast`) does not expose an API for Yomu to dynamically switch between integrated (Intel) and discrete (NVIDIA) GPUs between library browsing and active reading. `WgpuContext` binds a single `wgpu::Device` at startup.

### 3.3 Presentation & VSync (`wgpu_renderer.rs`)
- `WgpuRenderer::surface_configuration` ([wgpu_renderer.rs#L468-L481](file:///home/sabisho/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-fast-wgpu-0.1.19/src/wgpu_renderer.rs#L468-L481)) defaults to `wgpu::PresentMode::Fifo` (strict VSync, `desired_maximum_frame_latency: 2`), preventing tearing and capping presentation to monitor refresh.

---

## 4. CPU vs. GPU Workload Distribution

| Pipeline Stage | Current Execution | Optimal Execution | Assessment |
|---|---|---|---|
| Archive read & inflate | CPU (background thread) | CPU (background thread) | Optimal |
| JPEG / PNG / WebP decode | CPU (`zune-jpeg` / `image`) | CPU (background thread) | Optimal (`wgpu` has no HW image decode) |
| Downscaling large scans | CPU (`fast_image_resize` `CatmullRom`) | CPU (until GPU mipmaps exist) | Intentional quality requirement (`mip_level_count: 1` in GPUI) |
| BGRA swizzle | CPU (`imaging.rs`) | CPU (matches `Bgra8Unorm` atlas) | Optimal |
| Atlas upload copy | CPU UI thread (`swizzle_upload_data` `bytes.to_vec()`) | **Eliminate extra copy** (upstream `gpui-fast-wgpu`) | **Bottleneck:** copies 11–54 MiB on UI thread per page upload |
| Quad rasterization, clipping, compositing, zoom/pan | GPU (`wgpu` `fs_poly_sprite`) | GPU | Optimal |

---

## 5. Key Architectural Bottlenecks Identified

1. **UI-Thread `bytes.to_vec()` Copy on Texture Upload (`wgpu_atlas.rs:386-397`):** `swizzle_upload_data` unconditionally clones `bytes` into `PendingUpload.data` even when `format == wgpu::TextureFormat::Bgra8Unorm` (no swizzle needed).
2. **Oversized Texture Limit Panic Risk (`window.rs:5636`, `fast/atlas.rs:17`):** `WgpuAtlasTextures::allocate` returns `None` if width or height exceeds `device.limits().max_texture_dimension_2d` (e.g. a 10K–16K+ vertical webtoon strip on an 8192-limit GPU), and `window.rs::paint_image` calls `.expect("Callback above only returns Some")` — which will **panic** if an unscaled/large image exceeds `max_texture_dimension_2d`. (Yomu's `TIERS` cap at `6144`, mitigating this for normal pages, but `max_w`/`max_h` in `decode_fit_bgra` for `tier 6144` keeps `<= 6144`).
3. **Packed Atlas Blocks Mipmaps (`wgpu_atlas.rs:216`):** `mip_level_count: 1` + 0px tile padding in `BucketedAtlasAllocator` prevents safe GPU mipmapping without tile-edge bleeding.
4. **Dual CPU + GPU Texture Retention (`gpui-fast/src/assets.rs:43`):** `RenderImage` keeps the full CPU BGRA `Frame` after GPU upload.
