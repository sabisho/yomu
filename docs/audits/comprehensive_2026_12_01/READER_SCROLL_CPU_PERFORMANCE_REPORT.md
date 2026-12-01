# Yomu — Reader Scrolling CPU Performance Investigation Report

**Date:** 2026-12-02  
**Target:** Yomu (`26.11.0`, Rust 2024, GPUI Kit `0.11.0` / `gpui-fast 0.1.19` / `gpui-fast-wgpu`)  
**Environment:** Linux (NixOS), Wayland (`WAYLAND_DISPLAY=wayland-0`, compositor `umbriel`), 1920×1080 @ 60.052 Hz (scale 1), Intel Core i5-10300H (4 cores / 8 threads, 2.50–4.50 GHz), NVIDIA GeForce GTX 1650 (4096 MiB)  
**Scope:** Strictly read-only investigation (no source code, Cargo, or vendor modifications).

---

## 1. Executive Summary

Live profiling of the release binary (`./target/release/yomu`) under isolated `YOMU_DATA_DIR` reproduces the reported **3–5% process-wide CPU** figure during warm scrolling:

- **Continuous Reader Rapid Scroll (30 Hz input, 60 Hz frames, warm GPU):** **`3.51%` process-wide** (**`28.12%` of 1 core**, ~4.68 ms CPU per 16.65 ms frame), **100% on the single `yomu` UI thread**.
- **Single-Page Zoomed 2.0× Rapid Pan (30 Hz input, 60 Hz frames, warm GPU):** **`3.64%` process-wide** (**`29.11%` of 1 core**), proving the bottleneck is **not** specific to `ContinuousLayoutCache` or `vertical_scrollbar`.
- **Library (`ContinueReading`) Rapid Scroll (30 Hz input):** **`2.02%` process-wide** (**`16.19%` of 1 core**).
- **Stationary Idle (Library, Reader before scroll, Single-Page zoomed, and 5s+ post-scroll):** **`0.00%` CPU** (0.0% UI thread, 0.0% workers).

**Key Finding:** Yomu does **not** re-decode images, re-upload GPU textures, regenerate mipmaps, or leak `request_animation_frame()` ticks during warm scrolling. Instead, the `28–29%` single-core (`3.5–3.6%` process-wide) CPU usage comes from **rebuilding, laying out (Taffy), prepainting, and painting the entire monolithic `Yomu` view subtree—including the hidden `opacity(0.0)` `reader_header` `Toolbar`/`DropdownMenu`s and `lateral_turners`—on every scroll event and every vsync frame**, combined with GPUI's per-frame `Scene` + `wgpu` staging/command-encoder/present submission (~2.7 ms/frame baseline + ~2.0 ms/frame reader chrome overhead).

---

## 2. Measurement Methodology and Results

### 2.1 Environment & Tools
- **Tools Available in NixOS `devenv`:** `/proc/<pid>/stat`, `/proc/<pid>/task/*/stat`, `/proc/<pid>/task/*/status`, `/proc/<pid>/smaps_rollup`, `nvidia-smi`, `wtype` (Wayland virtual keyboard), `wayland-info`.
- **Tools Unavailable:** `perf` and `pidstat` are not installed in the environment (`kernel.perf_event_paranoid = 2`). Per-frame GPU/CPU internal timers were not added to avoid modifying source code.
- **Test Corpus & Settings:** Isolated `YOMU_DATA_DIR=/tmp/yomu_prof_data` with `Vagabond v01 (2008) (VIZBIG) (Scan) (HQ) (Colored Council).cbz` (694 pages), release binary `./target/release/yomu`, window 1180×780, `Gruvbox Light`, `animate: true`, `fit: Page`, `webcomics: true`.
- **CPU Normalization:**
  - **1-Core %:** `((Δutime + Δstime) / CLK_TCK) / Δwall * 100%` (matches `top` Irix mode).
  - **8-Core (Process-Wide) %:** `1-Core % / 8` (matches `top` Solaris mode / system-wide CPU %).

### 2.2 Scenario Results Matrix

| Scenario | Duration | 1-Core CPU | 8-Core CPU | UI Thread (`yomu`) | Workers (`Worker-0..7`) | `vctx/s` (UI) | `nvctx/s` (UI) | RSS (`Private_Dirty`) | GPU Util / VRAM |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| **1. Library Visible (Idle)** | 4.00s | **0.00%** | **0.00%** | 0.00% | 0.00% | < 2 | 0.0 | 171.2 MiB (39.7 MiB) | 6–7% / 127 MiB |
| **2. Reader Stationary (Warm Idle)** | 4.00s | **0.00%** | **0.00%** | 0.00% | 0.00% | < 2 | 0.0 | 265.8 MiB (133.3 MiB) | 6% / 127 MiB |
| **3. Slow Scroll (Warm GPU, 5 Hz `Down`/`Up`)** | 4.19s | **12.64%** | **1.58%** | 12.40% | 0.00% | 128.6 | 14.1 | 266.1 MiB (133.6 MiB) | 6–7% / 127 MiB |
| **4. Rapid Scroll (Warm GPU, 30 Hz `Down`/`Up`)** | 5.04s | **27.96%** | **3.49%** | 27.96% | 0.00% | 154.1 | 59.3 | 266.2 MiB (133.7 MiB) | 6–7% / 127 MiB |
| **4b. Continuous Rapid Scroll (Repeat Run)** | 3.77s | **28.12%** | **3.51%** | 28.12% | 0.00% | 158.3 | 61.0 | — | — |
| **4c. Single-Page Zoomed 2.0× Rapid Pan (30 Hz)** | 3.74s | **29.11%** | **3.64%** | 29.38% | 0.00% | 148.2 | 58.2 | — | — |
| **4d. Library (`ContinueReading`) Rapid Scroll (30 Hz)** | ~3.0s | **16.19%** | **2.02%** | 16.19% | 0.00% | — | — | 171.2 MiB | 6–7% / 127 MiB |
| **5. Trackpad Momentum Scroll** | — | *Unmeasured* | *Unmeasured* | — | — | — | — | — | *No physical/virtual trackpad injector (`uinput` restricted); code-verified identical to 60 Hz animation path in `advance_animations`* |
| **6a. Post-Scroll Stationary (1s–5s)** | 4.00s | **1.25%** | **0.16%** | 1.25% | 0.00% | 17.0 | 0.0 | 266.2 MiB (133.7 MiB) | 6–7% / 127 MiB |
| **6b. Post-Scroll Stationary (5s–9s)** | 4.00s | **0.00%** | **0.00%** | 0.00% | 0.00% | < 2 | 0.0 | — | — |
| **7. Single-Page Zoomed 2.0× Stationary** | 4.00s | **0.00%** | **0.00%** | 0.00% | 0.00% | < 2 | 0.0 | — | — |
| **8. Cold Scroll into Undecoded Pages (10 Hz `Page_Down`)** | 4.38s | **84.76%** | **10.60%** | 19.65% | ~61.9% | 135.9 | 24.4 | 578.3 MiB (445.3 MiB) | 6–7% / 127 MiB |

*Note on `nvidia-smi` GPU utilization:* System-wide baseline GPU utilization (compositor + IDE) was 6–7% (127 MiB VRAM), indistinguishable from Yomu's lightweight textured-quad workload during warm scrolling.

---

## 3. Complete Scroll-to-Render Execution Path

| Stage | Source File & Function | Thread | Frequency | Redundant / Reducible? |
|---|---|---|---|---|
| 1. Wayland Input | `gpui-fast-linux-0.1.19/src/linux/wayland/client.rs` (`wl_pointer::Event::Axis` / `Frame`) | UI | Per compositor input frame | No (note: `AxisStop` is ignored; `TouchPhase::Moved` always emitted) |
| 2. Wheel / Key Dispatch | `src/app/views/reader.rs` (`on_scroll`) -> `src/app/reader_controller.rs` (`on_wheel`, `scroll`) | UI | Per scroll/key event | Low cost; calls `cx.notify()` on every event |
| 3. Momentum / Stillness | `src/app/reader_controller.rs` (`schedule_reader_stillness_check`), `src/motion.rs` (`KineticScroll`, `step_scroll`) | UI + 35ms timer | 1 timer per gesture; `step_scroll` per frame | Necessary; `advance_animations` calls `Instant::now()` even when `kinetic` is idle |
| 4. Entity Notification | `gpui-fast-0.1.19/src/window.rs` (`request_animation_frame` -> `on_next_frame` -> `cx.notify(entity)`) | UI | Once per vsync while animating | Marks root `Yomu` dirty, bypassing `fast::retained` subtree reuse |
| 5. Reader Sync | `src/main.rs` (`Yomu::render`) -> `src/app/reader_controller.rs` (`sync_reader`) | UI | Once per frame | `settle(&vp)` called 2× in continuous/single-page; `ReaderSyncKey` skips eviction/prefetch when on same page |
| 6. Continuous Visibility | `src/app/reader_state.rs` (`continuous_visible_range`, `ensure_continuous_cache`) | UI | 2× per frame (`sync_reader` + `render_reader`) | $O(\log N)$ binary search; fast, but called redundantly |
| 7. Element Construction | `src/app/views/reader.rs` (`render_reader`) -> `src/ui/reader.rs` (`render_reader`, `reader_header`, `lateral_turners`, `page_layer`) | UI | **Full rebuild every frame** | **YES — Primary avoidable CPU cost** (~2.0 ms/frame) |
| 8. Layout & Prepaint | `gpui-fast-0.1.19/src/window.rs` (`Window::draw`) -> Taffy layout, hitboxes, dispatch tree | UI | Every frame `Yomu` is dirty | **YES** — Re-lays out entire `Toolbar` + `Button`s + `DropdownMenu`s every frame |
| 9. Paint & Atlas Lookup | `gpui-fast-0.1.19/src/elements/img.rs` (`Img::paint`) -> `window.rs` (`paint_image`) -> `wgpu_atlas.rs` (`get_or_insert_with`) | UI | Per visible page per frame | Atlas lookup is $O(1)$ hash hit (no upload) |
| 10. WGPU Encode & Submit | `vendor/gpui-fast-wgpu/src/fast/frame.rs` (`record_into`, `upload`, `draw_scene`) -> `wgpu_renderer.rs` (`draw`) | UI | Once per frame | `BindGroupCache` reuses bind groups; `write_buffer` + `command_encoder` + `submit` + `present` (`Mailbox`) |
| 11. Frame Pacing | `gpui-fast-linux-0.1.19/src/linux/wayland/window.rs` (`draw`, `frame_callback_fired`) | UI | Once per compositor `wl_surface.frame` | Cleanly parks (`FrameLoop::Parked`) when idle |

---

## 4. Texture Reuse, Uploads, and Cache Verification

Code inspection and live memory/thread telemetry confirm **no redundant decoding or GPU uploads occur during warm scrolling**:
1. **GPU Texture Stability:** `page_layer` passes `&Arc<RenderImage>` to `img(image.clone())`. `Window::paint_image` queries `sprite_atlas.get_or_insert_with(RenderImageParams { image_id: data.id, frame_index }.into(), ...)`. In `vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`, `get_or_insert_with` hits `tiles_by_key` and returns the existing `AtlasTile` immediately without allocating or uploading.
2. **Mipmaps:** Standalone page textures (`>= 1024 px` or `>= 1024×768`) generate mipmaps once inside `WgpuAtlasTextures::before_frame()` via `pending_mipmaps.drain(..)`. During warm scrolling, `pending_mipmaps` and `pending_uploads` remain empty.
3. **`BoundedCoverCache` Isolation:** `BoundedCoverCache` (`src/ui/cover_cache.rs`) only wraps `render_two_pane_shell` in `src/app/views/shell.rs`. Reader pages use `ImageSource::Render(Arc<RenderImage>)` and never touch `BoundedCoverCache`.
4. **Pixel Processing:** Zero CPU-side image decoding or `fast_image_resize` work occurs during warm scrolling (`Worker-0..7` = `0.00%` CPU, RSS flat at 266.1–266.2 MiB).

---

## 5. UI, Layout, Animation, and GPU Synchronization Findings

### 5.1 Animation & Frame Scheduling
- `Yomu::render` (`src/main.rs:163-171`) only calls `window.request_animation_frame()` when `reader_animating || scroll_animating || collections_animating || view_swipe_animating` is `true`.
- Stationary idle consumes **0.00% CPU**. The brief `1.25%` 1-core (`17.0 vctx/s`) activity in the 1s–5s post-scroll window corresponds to the debounced progress save / scrollbar auto-hide fade settling, after which CPU drops to **0.00%** (5s–9s).
- `step_scroll` (`src/motion.rs:25, 60-70`) snaps within `SNAP_PX = 0.05` px (`tau = 0.06` s), stopping cleanly within ~0.45 s after a single key tap.

### 5.2 GPU Synchronization
- `WgpuRendererCore::draw` (`vendor/gpui-fast-wgpu/src/wgpu_renderer.rs:1098-1179`) uses `PresentMode::Mailbox` on Wayland (`gpui-fast-linux-0.1.19/src/linux/wayland/window.rs:590`), paced by `wl_surface.frame` callbacks.
- `BindGroupCache` (`vendor/gpui-fast-wgpu/src/fast/bind_groups.rs`) caches texture and storage bind groups across frames (`KEEP_FRAMES = 2`), avoiding per-frame `wgpu::Device::create_bind_group` churn.
- No `device.poll(Maintain::Wait)` or CPU/GPU readbacks occur in the render path.

---

## 6. Classified Findings & Ranked Optimization Opportunities

### Finding 1 — **High:** Full `reader_header` and `lateral_turners` Reconstruction on Every Scroll Frame
- **Location:** `src/ui/reader.rs` (`render_reader` L929–1003, `reader_header` L219–482, `lateral_turners` L485–558); `src/app/views/reader.rs` (`Yomu::render_reader` L14–187).
- **Execution Path:** `cx.notify()` / `request_animation_frame()` -> `Yomu::render` -> `render_reader` -> `reader_header` & `lateral_turners` -> `Window::draw` (Taffy layout + prepaint + paint).
- **Evidence:** Single-Page Rapid Pan (`29.11%` 1-core) and Continuous Rapid Scroll (`28.12%` 1-core) are both ~12–13% of 1 core (~2.0 ms/frame) higher than Library `ContinueReading` Rapid Scroll (`16.19%` 1-core), despite the Reader only drawing 1–2 already-uploaded image quads.
- **Why It Happens:** `Yomu` is a monolithic `Entity<Yomu>`. `reader_header` (a `Toolbar` with 3 `ToolbarGroup`s, 6 `Button`s, 2 `DropdownMenu`s with nested menu closures, SVG `Icon`s, tooltips, `Tag`, and `Label`) and `lateral_turners` (2 `Button`s) are plain functions rebuilt from scratch every frame—even when `opacity(0.0)`—preventing `gpui-fast`'s `RetainedState` from reusing them.
- **Necessary?** No. Their state only changes on page change, fit/layout/direction/override change, menu open/close, or hover.
- **Expected Impact:** **~35–45% reduction in Reader UI-thread CPU** (saving ~1.5–2.0 ms/frame; dropping 1-core CPU from ~28% to ~16–18%, or ~2.0–2.3% process-wide).
- **Optimization:** Extract `reader_header` (and `lateral_turners`) into a dedicated retained child `Entity` view (or `gpui::cached_view`) that only calls `cx.notify()` when its inputs (`book_title`, `current_page_str`, `fit_mode`, `page_layout`, `header_menu_open`, etc.) change, or omit `DropdownMenu` / button subtrees when not hovered and `header_menu_open == false` (retaining only the lightweight 56 px hover hitbox).
- **Risks:** Must preserve hover reveal (`group_hover("reader-top")`), tooltip hitboxes, and `header_menu_open` state.

### Finding 2 — **High:** Monolithic `Yomu` View Prevents Retained Subtree Reuse of Unchanging Reader Chrome
- **Location:** `src/main.rs` (`impl Render for Yomu` L119–256), `gpui-fast-0.1.19/src/fast/retained.rs`.
- **Execution Path:** Every scroll offset change (`reader.off.1`) invalidates `Entity<Yomu>`, forcing `Window::draw` to re-run Taffy layout, prepaint, and paint for the entire window root instead of only the scrolling page canvas.
- **Evidence:** `ContinueReading` rapid scroll still consumes `16.19%` 1-core (`2.02%` 8-core) because `Yomu::render` rebuilds `Sidebar` + `Toolbar` + `ContinueReading` every frame.
- **Necessary?** No. During active scrolling, only the page canvas (`page_layer` positions) and scrollbar thumb offset change.
- **Expected Impact:** Isolating the page canvas into its own `Entity<ReaderCanvas>` (or separating `Yomu` shell chrome from the active canvas) lets `gpui-fast`'s `RetainedState` copy unchanged subtrees verbatim. Combined with Finding 1, UI-thread CPU during warm scrolling can approach **~8–14% of 1 core (~1.0–1.8% process-wide)** at 60 Hz.
- **Risks:** Requires careful state synchronization between `Yomu` and child view entities without introducing stale props.

### Finding 3 — **Medium:** `page_layer` Lacks `ElementId` and Viewport Pre-Clipping, Triggering Full-Page Layout Bounds
- **Location:** `src/ui/reader.rs` (`page_layer` L112–126, `render_reader` L630–635).
- **Execution Path:** `page_layer` builds an anonymous `img(image.clone()).absolute().left(...).top(...).w(...).h(...)` every frame; `Window::paint_image` intersects `bounds` with `image_bounds` (not viewport) and snaps bounds.
- **Necessary?** Positioning is necessary, but anonymous `Img` cannot preserve `ImgState` across frames, and Taffy still computes layout for every `Img` every frame.
- **Expected Impact:** Moderate reduction in Taffy/element-state overhead (especially when 2–3 pages are visible).
- **Optimization:** Assign stable `ElementId::NamedInteger("reader-page", ix as u64)` to `page_layer` and consider a lightweight custom `Element` for the continuous page strip that paints `window.paint_image` directly without Taffy node allocation per page.
- **Risks:** Ensure `ElementId` uniqueness across spreads/modes.

### Finding 4 — **Low:** Redundant `settle()`, `ensure_continuous_cache()`, and `Instant::now()` Calls Per Frame
- **Location:** `src/app/reader_controller.rs` (`sync_reader` L1402–1406), `src/app/reader_state.rs` (`advance_animations` L863–966), `src/ui/reader.rs` (`render_reader` L617–619).
- **Evidence:** `reader.settle(&vp)` is called twice per `sync_reader` tick in both continuous and non-continuous modes; `continuous_visible_range` / `ensure_continuous_cache` is called in both `sync_reader` and `render_reader`; `Instant::now()` is called in `advance_animations` even when `kinetic.last_motion_time.is_none()`.
- **Expected Impact:** Small (< 1–2% of frame time), clean code-hygiene win.
- **Optimization:** Cache `visible_continuous` and `doc_height` from `sync_reader` (or compute once per frame) and guard `check_stillness_timeout` with `self.kinetic.is_awaiting_release()`.

---

## 7. Recommended Implementation Sequence & Validation Plan

1. **Step 1 (Highest ROI):** Decouple `reader_header` and `lateral_turners` from per-frame `render_reader` rebuilds (either via a dedicated `Entity<ReaderHeader>` leveraging `gpui-fast` retained caching, or lazy-building the full `Toolbar`/`DropdownMenu` tree only when hovered or `header_menu_open` is true).
2. **Step 2:** Isolate the reader page canvas (`Entity<ReaderCanvas>`) from `Yomu` and replace per-page Taffy `div`/`img` layout with a direct `Element` (or stable `ElementId`s) that calls `window.paint_image` for visible pages.
3. **Step 3:** Deduplicate `settle(&vp)` / `continuous_visible_range` between `sync_reader` and `render_reader`, and guard `Instant::now()` in `advance_animations`.
4. **Validation Plan:** Re-run the exact `/proc/<pid>/stat` + `/proc/<pid>/task/*/stat` 30 Hz `Down`/`Up` warm-scroll benchmark at 1180×780 @ 60 Hz before and after each step, plus `devenv shell cargo test --all-targets`. If deeper per-function flamegraphs are needed later, add `perf` to `devenv.nix` or temporary `Instant` scopes around `sync_reader` vs `render_reader` vs `WgpuRenderer::draw`.

---

## 8. Final Verdict

- **Is 3–5% CPU during warm scrolling expected for this architecture?**  
  **Partially, given the current monolithic view structure, but it is higher than necessary.** On an 8-thread CPU at 60 Hz, `3.5–3.6%` process-wide equals **`28–29%` of a single core (~4.7 ms/frame)**. Roughly **~2.7 ms/frame (`16.2%` of 1 core)** is GPUI's baseline full-window redraw + WGPU submission (`ContinueReading` reference), while **~2.0 ms/frame (`12–13%` of 1 core)** is unnecessary overhead in the Reader itself.
- **Is there evidence of unnecessary CPU work?**  
  **Yes.** Rebuilding the entire `reader_header` (`Toolbar`, `Button`s, `DropdownMenu`s, `Tag`, `Label`) and `lateral_turners` on every scroll frame—even while `opacity(0.0)`—plus rebuilding the monolithic `Yomu` view tree so `gpui-fast`'s `RetainedState` cannot reuse unchanged subtrees.
- **Is the current implementation efficient?**  
  **GPU texture reuse, mipmapping, decoding, and idle parking (`0.00%` CPU) are very efficient.** The **UI element tree construction and layout invalidation** during active scrolling are **not** yet taking advantage of `gpui-fast`'s retained subtree architecture.
- **What should be optimized first?**  
  **`reader_header` / `lateral_turners` retention or hover-gating** (Finding 1), followed by **isolating the reader canvas from monolithic `Yomu` invalidation** (Finding 2).
- **What CPU usage is realistically achievable without compromising smoothness or image quality?**  
  At 60 Hz on this hardware, **`~1.0–1.8%` process-wide (`~8–14%` of 1 core, ~1.3–2.3 ms/frame)** is realistically achievable without sacrificing 60/144 Hz smoothness, mipmapped trilinear quality, or responsiveness.
