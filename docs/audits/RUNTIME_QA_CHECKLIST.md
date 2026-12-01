# Yomu — Linux/Wayland Runtime QA Checklist (Phase G.3)

**Date:** 2026-12-01  
**Environment:** NixOS Linux (`x86_64`, Wayland `wayland-0`), Intel Core i5-10300H, NVIDIA GeForce GTX 1650 (Vulkan), `./target/release/yomu` (`rustc 1.99.0`).

---

## 1. Runtime-Verified Items (Live `./target/release/yomu` on `wayland-0`)

| Item | Status | Evidence |
|---|---|---|
| **Application Startup & Clean Shutdown** | **VERIFIED** | Launched cleanly on `wayland-0`, zero stdout/stderr errors, exited cleanly on `SIGTERM`. |
| **CLI CBZ Import (`ComicInfo.xml` + 1024×1536 PNG)** | **VERIFIED** | `VmRSS = 193,856 kB` (`189.3 MiB`) at `t = 4 s`, `24` threads, 0 errors. |
| **Live Idle CPU & Memory Behavior** | **VERIFIED** | `169.5 MiB` `VmRSS`, `2` voluntary ctx switches over `8 s` (`0.25/sec`), `0` non-voluntary preemptions. |
| **Vulkan Standalone Texture & GPU Mipmaps** | **VERIFIED** | `phase_d_gpu_bench` on NVIDIA GTX 1650 verified `2048²`–`8192²` uploads & `Lanczos3`-validated mipmaps. |

---

## 2. Headless `TestAppContext`-Verified Items (Not Live Compositor Visual)

| Item | Status | Evidence |
|---|---|---|
| **Library Loading, Scrolling, Search, Sort, Grouping** | **HEADLESS-VERIFIED** | `520` active unit/UI tests passing (`test_virtual_grid_*`, `test_stage4_*`, `test_stage7_*`). |
| **Sidebar Collection Navigation** | **HEADLESS-VERIFIED** | `test_sidebar_collections_*` passing. |
| **Grid & List Keyboard Focus (`Arrows`, `h/j/k/l`, `Enter`, `x`)** | **HEADLESS-VERIFIED** | `test_phase_g2_library_keyboard_navigation_and_selection` passing. |
| **Reader Page Navigation, Spreads, Continuous, Zoom, Progress** | **HEADLESS-VERIFIED** | `test_phase_d1_interactive_workflows_and_budget_pressure`, `test_sustained_long_reading_session_stability` passing. |
| **Next / Previous Volume Navigation (`]` / `[`)** | **HEADLESS-VERIFIED** | `test_phase_g2_reader_next_prev_volume_and_boundaries` passing. |
| **`ComicInfo.xml` Parsing, Persistence & `Details` View** | **HEADLESS-VERIFIED** | `comic_info_*` & `test_phase_g3_comic_info_details_sparse_and_complete` passing. |
| **Mode-Aware `?` Help Overlay, Settings & Theme Changes** | **HEADLESS-VERIFIED** | `test_help_overlay_adapts_to_vim_mode`, `theme_action_changes_and_cycles_theme` passing. |

---

## 3. Blocked / Unverified Items (Tool & Environment Limitations)

| Item | Status | Reason / Limitation |
|---|---|---|
| **Interactive Wayland Pointer/Key Injection & Visual Screenshots** | **BLOCKED / UNVERIFIED** | `wtype`, `ydotool`, `xdotool`, and `grim` are not installed in this environment. |
| **Wayland Drag-and-Drop & XDG Portal File Dialogs** | **UNVERIFIED** | Requires interactive user/compositor session. |
| **Fractional HiDPI Scaling & Intel iGPU Runtime Fallback** | **UNVERIFIED** | Not exercised interactively on a multi-scale/Intel-primary Wayland session. |
| **Live Driver VRAM Byte Counters & Scanout Frame Pacing** | **UNVERIFIED** | `vulkaninfo`, `perf`, and GPU timestamp/VRAM hooks unavailable. |
| **Windows & macOS Runtime** | **UNVERIFIED** | Linux-only environment; never claim Windows/macOS compatibility from Linux testing. |
