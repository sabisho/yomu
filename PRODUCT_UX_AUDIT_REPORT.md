# Yomu — Product Quality & UX Audit Report (Phase G)

**Date:** 2026-12-01  
**Mode:** Read-Only Product, UX, Visual Consistency & Reliability Audit  
**Baseline:** Yomu `26.11.0`, Rust 2024 (`#![forbid(unsafe_code)]`), `gpui-kit 0.11.0` (`gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19`, `wgpu 30.0.1`), **513 active tests passing**.

---

## 1. Executive Summary

Yomu is a remarkably solid, fast, and reliable offline-first manga/comic reader on Linux/Wayland. Core workflows—atomic persistence (`library.json` v3 + `progress.json` v1), archive safety (`CBZ`/`CBR`/`ZIP`/`RAR` + folders), dual-page spread planning, continuous vertical scrolling, trackpad/pinch gestures, virtualized 10,000-book library grids, and sidebar collection navigation—are already cleanly engineered.

However, source-level inspection identified **zero P0 critical defects** and several **high-impact usability issues and functional gaps** that directly affect day-to-day manga reading:
1. **No Next/Previous Volume Navigation in Reader:** Finishing Volume 1 forces the user to exit to the library to open Volume 2.
2. **Broken `Enter` Key & Missing Arrow/Cursor Navigation in Library:** `app_shortcuts` advertises `"Enter or Left Click"` to open manga, yet `on_library_key` does not handle `Enter` or grid/list cursor navigation, and `"x"` only toggles the first book in the current view (`order.first()`).
3. **`HELP` Overlay (`?`) Hardcoded to Vim Keybindings:** `src/ui/overlays.rs::HELP` shows Vim-only bindings (`j, k, h, l`, `gg / G`, `zh / z1`) even when `vim_mode == false`.
4. **No `ComicInfo.xml` / Real Metadata in Details View:** `src/ui/details.rs` synthesizes placeholder synopsis text and generic tags rather than parsing local archive metadata (`ComicInfo.xml`).
5. **Minor Visual/UX Inconsistencies:** `help_overlay` uses `Tag::secondary()` for keycaps instead of native `Kbd`, `Details` shows an in-page `"Back to Library"` button alongside the toolbar's `group-back` chevron, and `reader_header` has no keyboard/touch toggle for non-hover displays.

---

## 2. Prioritized Findings Summary

| ID | Finding | Classification | Area |
|---|---|---|---|
| **UX-1** | `Enter` advertised in Shortcuts but does nothing in Library; no keyboard card/row cursor navigation; `x` only toggles `order.first()` | **High-impact usability issue** | Library (`src/app/keybindings.rs`, `src/ui/overlays.rs`) |
| **UX-2** | Reader lacks Next/Previous Book (Volume) navigation at book boundaries or in header/menu | **Functional gap** | Reader (`src/app/reader_controller.rs`, `src/ui/reader.rs`) |
| **UX-3** | Reader `?` Help overlay (`HELP`) is hardcoded to Vim bindings when `vim_mode == false` | **High-impact usability issue** | Reader (`src/ui/overlays.rs`) |
| **UX-4** | Details inspector displays synthesized placeholder synopsis/tags; no `ComicInfo.xml` parsing | **Functional gap** | Library Details (`src/ui/details.rs`, `src/library.rs`) |
| **UX-5** | `help_overlay` renders keycaps with `Tag::secondary()` while Settings Shortcuts uses `Kbd` | **Visual consistency issue** | Overlays (`src/ui/overlays.rs`) |
| **UX-6** | `Details` view has an in-page `"Back to Library"` button while toolbar also exposes `group-back` | **Visual consistency issue** | Details / Toolbar (`src/ui/details.rs`, `src/ui/toolbar.rs`) |
| **UX-7** | Reader header (`reader_header`) is hover-revealed only (no keyboard/tap toggle for touch/keyboard-only users) | **Minor polish** | Reader (`src/ui/reader.rs`, `src/app/keybindings.rs`) |
| **UX-8** | Sidebar Collections (`v_virtual_list`, `CollectionSort`, context menus), atomic persistence, missing-file handling, and Settings organization | **Already acceptable** | Shell / Persistence / Settings |
| **UX-9** | Live Wayland visual alignment, DnD/portal file dialogs, HiDPI fractional scaling, Windows & macOS runtime | **Unverified** | Platform / Runtime |

---

## 3. Source-Level vs. Runtime Verification Boundary

- **Verified via Source & 513 Headless Tests:** All state machines, keybindings, persistence recovery, archive bounds, layout math, and GPUI Kit component trees.
- **Verified on Live Wayland (`wayland-0`):** Release binary startup, CBZ CLI import, idle CPU/RSS, and clean `SIGTERM` exit.
- **Unverified:** Interactive Wayland pointer/hover/drag-and-drop/XDG portal dialogs, multi-monitor fractional HiDPI rendering, and all macOS/Windows runtime behavior.
