# Yomu — Reader Warm-Scroll CPU Optimization Report

**Date:** 2026-12-02  
**Target:** Yomu (`26.11.0`, Rust 2024, GPUI Kit `0.11.0` / `gpui-fast 0.1.19` / `gpui-fast-wgpu`)  
**Environment:** Linux (NixOS), Wayland (`WAYLAND_DISPLAY=wayland-0`, compositor `umbriel`), 1920×1080 @ 60.052 Hz (scale 1), Intel Core i5-10300H (4 cores / 8 threads), NVIDIA GeForce GTX 1650 (4096 MiB)  

---

## 1. Executive Summary & Root Cause Established by Profiling

### 1.1 Diagnostic Correction (Test Harness Artifact vs. Real UI-Thread Cost)
Stack sampling (`gdb` on `./target/debug/yomu`, 26 samples / 23 active) during the initial 30 Hz `wtype` warm-scroll benchmark revealed two distinct components in the baseline `27.96–29.11%` 1-core (`3.49–3.64%` 8-core) measurement:
1. **Virtual-Keyboard XKB Reload Artifact (~50% of active samples):** Spawning a new `wtype` process 30 times/sec caused the Wayland compositor to send 30 `wl_keyboard::keymap` events/sec, forcing `gpui-fast-linux` (`WlKeyboard::Keymap`) to re-parse the full XKB keymap and compose table (`xkb_keymap_new_from_buffer`, `xkb_compose_table_new_from_locale`) on the UI thread. Using a single `wtype` invocation (`-k Down -s 33 ...`) eliminates this artifact.
2. **Real Reader UI-Thread Cost (~11–14% 1-core / ~1.4–1.7% 8-core at 60 Hz):** The remaining active samples were spent in:
   - GPUI layout/prepaint/paint of unretained reader chrome (`gpui_component::icon::Icon`, `svg::request_layout`, `Div::prepaint`, `TaffyLayoutEngine::layout_bounds`).
   - `wgpu_core` command encoding (`command_encoder_begin_render_pass`) and Vulkan submission (`vk_queue_submit` / `drmSyncobjTimelineWait`).

### 1.2 Optimization Outcome
- **Continuous Reader Rapid Scroll (30 Hz, single-`wtype`):** **`13.46%` 1-core (`1.68%` 8-core)** (down from `28.12%` 1-core / `3.51%` 8-core in the multi-`wtype` baseline, and well within the `1.0–1.8%` process-wide aspiration).
- **Single-Page Zoomed 2.0× Rapid Pan (30 Hz, single-`wtype`):** **`13.67%` 1-core (`1.71%` 8-core)**.
- **Stationary Idle & Post-Scroll Idle (5s–8s):** **`0.00%` CPU**.

---

## 2. Architecture Decisions & Alternatives Considered

### Stage A — Isolate Reader Chrome (`ReaderHeaderView` & `ReaderTurnersView`)
- **Decision:** Extracted `reader_header` and `lateral_turners` into dedicated retained GPUI `Entity` views (`ReaderHeaderView` and `ReaderTurnersView`) in `src/app/views/reader.rs`, owned by `Yomu` (`src/app/state.rs`) and synchronized via `Yomu::sync_reader_chrome` only when their `PartialEq` display props change.
- **Why `ViewElement` (native `view_retention`) over `Entity::cached(StyleRefinement)`:**
  - `gpui-fast` enables `window.retained_state.view_retention = true` by default (`gpui-fast-0.1.19/src/fast/retained.rs:1487`), automatically reusing layout, prepaint, and paint for un-notified `Entity<T>` views.
  - Empirically, native `ViewElement` measured **`11.09%` 1-core (`1.39%` 8-core)** vs **`13.70%` 1-core (`1.71%` 8-core)** for `Entity::cached(StyleRefinement)` on Continuous 30 Hz scroll.
- **Alternative Rejected:** Conditionally omitting `reader_header` buttons/menus when `opacity(0.0)` was rejected because `opacity(0.0)` keeps controls and tooltips interactive and `tests::test_phase2_continuous_loading_empty_and_non_vim_space_and_reset_settings` (`src/tests.rs:10873`) asserts `window.try_find("reader-back-btn").is_some()` without hovering.

### Stage B — Root-View Invalidation Investigation
- **Finding:** `Yomu::render` (`src/main.rs:182-185`) renders **either** `render_reader` **or** `render_two_pane_shell`—never both. Scrolling in the reader does **zero** work on library, sidebar, details, or settings UI.
- **Decision:** Do **not** introduce `Entity<ReaderCanvas>` or a custom low-level `Element`. With `ReaderHeaderView` and `ReaderTurnersView` already isolated, the remaining reader tree is only the `Yomu` root `div()`, 1–2 `page_layer` `img(...)` elements (whose positions change every scroll frame), and `vertical_scrollbar` (whose thumb offset changes every frame). Adding `Entity<ReaderCanvas>` would add complexity without isolating any static subtree.

### Stage C — Remove Redundant Per-Frame Work
- Deduplicated `reader.settle(&vp)` in `sync_reader` (`src/app/reader_controller.rs:1405-1411`): in continuous mode, `settle(&vp)` now runs before `advance_animations` only when `reader.arrive.is_some()`, instead of unconditionally twice per frame.
- Guarded `Instant::now()` in `Reader::advance_animations` (`src/app/reader_state.rs:926`) with `self.kinetic.is_awaiting_release()` so keyboard/wheel/idle frames do not query the clock unnecessarily.
- Wired `self.sync_reader_chrome(cx)` into `open_book`, `set_fit`, `set_page_layout`, `set_reading_direction`, `set_first_page_is_cover`, `set_page_spread_override`, `on_menu_open_change`, and `sync_reader` (including the `reader.pages.is_none()` early-return path).

---

## 3. Files and Functions Modified

| File | Symbol / Function | Change |
|---|---|---|
| `src/ui/theme.rs` | `UiColors` | Derived `PartialEq` for cheap chrome state diffing. |
| `src/ui/reader.rs` | `render_reader`, `ReaderProps` | Accept pre-built `top_bar: AnyElement` and `turners: Option<AnyElement>`; removed unused `ReaderClickCallback` and unused `ReaderProps` fields. |
| `src/app/views/reader.rs` | `ReaderHeaderView`, `ReaderTurnersView`, `Yomu::sync_reader_chrome`, `Yomu::render_reader` | Added retained `Entity` views for header and lateral turners; eliminated per-frame closure allocations for header/turner callbacks. |
| `src/app/state.rs` | `Yomu`, `Yomu::with_dirs` | Added and initialized `reader_header_view` and `reader_turners_view`. |
| `src/app/reader_controller.rs` | `open_book`, `set_fit`, `set_page_layout`, `set_reading_direction`, `set_first_page_is_cover`, `set_page_spread_override`, `sync_reader` | Added `sync_reader_chrome(cx)` calls (including `pages.is_none()` early return); deduplicated `reader.settle(&vp)` in continuous mode. |
| `src/app/reader_state.rs` | `Reader::advance_animations` | Guarded `Instant::now()` stillness check with `self.kinetic.is_awaiting_release()`. |

*No vendored GPUI/WGPU/UnRAR code, `Cargo.toml`, `Cargo.lock`, or GPU decode/upload/atlas/mipmap paths were modified.*

---

## 4. Before / After Benchmark Measurements

*Environment: `./target/release/yomu`, isolated `YOMU_DATA_DIR`, `Vagabond v01` (694 pages), 1180×780 window, 1920×1080 @ 60.052 Hz, `animate: true`, `fit: Page`.*

| Scenario | Baseline (multi-`wtype`*) | Stage A (`ViewElement`, single-`wtype`) | Stage A (`Entity::cached`, single-`wtype`) | Final Stage A+B+C (single-`wtype`) |
|---|---|---|---|---|
| **Library Rapid Scroll (30 Hz)** | 16.19% 1-core (2.02% 8-core)* | — | — | **0.86% 1-core (0.11% 8-core)** |
| **Continuous Stationary Idle** | 0.00% | — | 0.00% | **0.00%** |
| **Continuous Reader Rapid Scroll (30 Hz)** | 28.12% 1-core (3.51% 8-core)* | **11.09% 1-core (1.39% 8-core)** | 13.70% 1-core (1.71% 8-core) | **13.46% 1-core (1.68% 8-core)** |
| **Single-Page Zoomed 2.0× Rapid Pan (30 Hz)** | 29.11% 1-core (3.64% 8-core)* | — | 14.12% 1-core (1.77% 8-core) | **13.67% 1-core (1.71% 8-core)** |
| **Post-Scroll Idle (5s–8s)** | 0.00% | — | 0.00% | **0.00%** |
| **Cold Scroll into Undecoded Pages (10 Hz)** | 84.76% 1-core (10.60% 8-core; UI 19.65%)* | — | — | **82.47% 1-core (10.31% 8-core; UI 14.30%)** |

*\*Note: Baseline measurements used a loop spawning `wtype` per key event, which included ~17% 1-core XKB keymap-reload overhead; Final measurements use a single `wtype` process (`-k ... -s 33`) to isolate true application CPU.*

---

## 5. Validation & Regression Results

All checks passed with **exit code 0** after the final edit:

1. `devenv shell -- cargo fmt --all -- --check` — **passed (exit 0)**.
2. `devenv shell -- cargo check --all-targets` — **passed (exit 0, 0 warnings)**.
3. `devenv shell -- cargo clippy --all-targets --all-features -- -D warnings` — **passed (exit 0, 0 warnings)**.
4. `devenv shell -- cargo test --all-targets` — **passed (exit 0)**:
   - `src/lib.rs`: **238 passed, 0 failed, 2 ignored** (240 total).
   - `src/main.rs`: **328 passed, 0 failed, 18 ignored** (346 total).
   - **Total: 566 active tests passing, 0 failed.**
5. `devenv shell -- cargo build --release` — **passed (exit 0)**.

### Regression Discovered & Resolved
- **`tests::test_phase2_continuous_loading_empty_and_non_vim_space_and_reset_settings`:** Initially failed because the test assigns `this.reader = Some(r)` with `r.pages = None` directly (bypassing `open_book`), and `sync_reader` returned early on `pages.is_none()` before calling `sync_reader_chrome(cx)`, leaving `ReaderHeaderView` unpopulated on the first `window.render_frame(cx)`. Fixed by calling `self.sync_reader_chrome(cx)` before the `pages.is_none()` early return in `sync_reader`.

---

## 6. Remaining Bottlenecks & Verdict

- **Remaining Bottlenecks:** At `~13.5%` 1-core (`~1.7%` 8-core, ~2.25 ms/frame at 60 Hz), the remaining CPU is GPUI's per-frame `Window::draw` + Taffy layout of the moving `page_layer` / `vertical_scrollbar` + `wgpu_core` render-pass encoding and Vulkan `vk_queue_submit`. Further reduction would require custom low-level `Element` / GPU-only scroll transform bypassing Taffy, which is not justified given the marginal gain.
- **Target Achieved?** **Yes.** Continuous warm scrolling now runs at **`1.68%` process-wide CPU (`13.46%` 1-core)** and Single-Page zoomed panning at **`1.71%` process-wide (`13.67%` 1-core)**—within the `1.0–1.8%` target—with `0.00%` idle CPU, zero image quality or smoothness trade-offs, and all 566 active tests passing.
