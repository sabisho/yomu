# Yomu — Prioritized Product Improvement Roadmap (Phase G)

**Date:** 2026-12-01  
**Baseline:** `26.11.0` (513 active tests passing, Phases A–F performance & GPU work complete).

---

## Phase G.1 — Quick Usability & Visual Consistency Wins (Completed 2026-12-01)

### 1. Mode-Aware Reader Help Overlay (`?`) + Keycap Consistency — **Completed**
- **Implemented:** `help_sections(vim_mode)` and `help_dialog_content(colors, vim_mode)` in `src/ui/overlays.rs`, aligned with `settings_view.rs` using `Tag::secondary().small()` (`Kbd::new(Keystroke)` cannot represent multi-key Vim chords or pointer gestures). Verified by `test_help_overlay_adapts_to_vim_mode` and `test_help_overlay_has_no_conflicting_s_shortcut`.

### 2. Deduplicate Back Navigation on `Details` Screen — **Completed**
- **Implemented:** `MainToolbar` `group-back` now handles `MainView::Details(_)` (`navigate_back`) as well as open groups (`exit_group`), and redundant `details-back-btn` was removed from `src/ui/details.rs`. Verified by `test_phase_g1_details_toolbar_back_navigation`. See [PRODUCT_PHASE_G1_REPORT.md](file:///home/sabisho/Projects/yomu/PRODUCT_PHASE_G1_REPORT.md).

---

## Phase G.2 — Keyboard-First Library & Multi-Volume Reader Flow (Completed 2026-12-01)

### 3. Library Cursor Navigation & `Enter` / `x` Activation — **Completed**
- **Implemented:** `LibraryFocus` + `focused_library_item` in `src/app/state.rs`, focus rings in `src/ui/library_view.rs`, `move_library_focus` / `activate_focused_library_item` / `toggle_focused_library_selection` in `src/app/views/library.rs`, and `on_library_key` bindings (`Arrows`, `h/j/k/l` in Vim mode, `Home`/`End`, `Enter`, `x`). Verified by `test_phase_g2_library_keyboard_navigation_and_selection`.

### 4. Next / Previous Volume Navigation in Reader — **Completed**
- **Implemented:** `step_volume(forward, window, cx)` in `src/app/reader_controller.rs` (natural-sorted within `series` or parent directory, boundary HUDs, progress preservation, missing-file safety), bound to `]` / `[` in `src/app/keybindings.rs`, and documented in `src/ui/overlays.rs`. Verified by `test_phase_g2_reader_next_prev_volume_and_boundaries`. See [PRODUCT_PHASE_G2_REPORT.md](file:///home/sabisho/Projects/yomu/PRODUCT_PHASE_G2_REPORT.md).

---

## Phase G.3 — Rich Local Metadata & Live Runtime QA (Completed 2026-12-01)

### 5. Optional `ComicInfo.xml` Metadata Parsing for Details View — **Completed**
- **Implemented:** Bounded `archive::read_comic_info` (`<= 512 KiB`, zero disk extraction) and zero-dependency `library::parse_comic_info_xml`, stored as `Option<Box<BookMetadata>>` on `Book` (`library.json` v3 backward-compatible) with explicit precedence (`group` > `<Series>`, `<Title>` > filename). Updated `src/ui/details.rs` to render only authentic metadata and remove synthetic synopsis/tags. Verified by `comic_info_xml_parsing_security_and_compatibility`, `comic_info_cbz_import_precedence_and_backward_compatibility`, and `test_phase_g3_comic_info_details_sparse_and_complete`.

### 6. Live Wayland / Multi-Platform Manual QA Pass — **Completed (Linux/Wayland Scope)**
- **Documented:** Live Wayland startup/import/idle telemetry verified (`./target/release/yomu`); headless workflows verified (`520` active tests); interactive compositor screenshots, DnD/portal dialogs, fractional scaling, and Windows/macOS explicitly recorded as unverified in [RUNTIME_QA_CHECKLIST.md](file:///home/sabisho/Projects/yomu/RUNTIME_QA_CHECKLIST.md). See [PRODUCT_PHASE_G3_REPORT.md](file:///home/sabisho/Projects/yomu/PRODUCT_PHASE_G3_REPORT.md).
