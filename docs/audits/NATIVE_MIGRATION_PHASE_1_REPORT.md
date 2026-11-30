# Native GPUI Kit 0.11.0 Migration — Phase 1 Implementation Report

**Phase:** Phase 1 — Accessibility & Native Semantics  
**Date:** 2026-11-30  
**Status:** Complete  

---

## 1. Files Modified

- `src/ui/toolbar.rs`
- `src/ui/library_view.rs`
- `src/ui/continue_reading.rs`
- `src/app/views/shell.rs`

---

## 2. Components Migrated & Refined

1. **Toolbar Native Child Preparation (`src/ui/toolbar.rs`):**
   - Set `.with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))` on `ToolbarGroup`s (`toolbar-nav-group`, `toolbar-actions-group`).
   - Migrated ghost `Button`s (`toolbar-sidebar-toggle`, `group-back`, `select-all`, `unselect-all`, `select-cancel`, `toolbar-csd-close`) from `.content(div().debug_selector(...).child(Button))` to `ToolbarGroup::child(Button.debug_selector(...))` so `ToolbarGroup` invokes `prepare_for_toolbar()` and roving focus sizing.
   - Kept `select-remove` on `.content(Button.debug_selector(...))` (without the redundant `div()` wrapper) because `Button::prepare_for_toolbar()` overrides `.danger()` to `.ghost()`.
   - Kept `toolbar-sort` on `.content(Button.debug_selector(...).dropdown_menu_with_anchor(...))` because `DropdownMenuPopover<Button>` does not implement `Sizable`.
   - Verified `Toggle` (`vendor/gpui-component/src/button/toggle.rs:173-176`) already forwards `.tooltip(...)` to `BaseToggle::accessibility_label(...)` internally and does not expose a separate `.accessibility_label(...)` method.

2. **Grid Poster Tile Accessibility (`src/ui/library_view.rs`):**
   - Added `.role(gpui_kit::Role::ListItem)` and `.aria_label(...)` to `library_poster_tile` in `render_book_card` and `render_folder_card`.

3. **Continue Reading Queue Accessibility (`src/ui/continue_reading.rs`):**
   - Added `.accessibility_label(item.display_title)` to `ListItem` in the Up Next queue.

4. **StatusBar Slot Semantics (`src/app/views/shell.rs`):**
   - Moved `view_title` from `StatusBar::new().child(...)` (center region) to `StatusBar::new().left(...)` (start-pinned region).

---

## 3. Behavior Preserved

- All `debug_selector`s (`group-back`, `select-all`, `unselect-all`, `select-remove`, `select-cancel`, `grouping-mode-toggle`, `view-mode-toggle`, `toolbar-sort`, `status-view-title`, `status-detail`) remain intact.
- `select-remove` retains its `.danger()` variant; `toolbar-sort` retains its anchored `PopupMenu`; `Toggle` controls retain their tooltip-backed accessibility labels.
- Pure-props `src/ui/` boundaries and `v_virtual_list` caching are unchanged.

---

## 4. Validation Results

All commands executed inside `devenv shell`:
- `cargo fmt --all -- --check`: exit code 0
- `cargo check --all-targets`: exit code 0
- `cargo clippy --all-targets --all-features -- -D warnings`: exit code 0
- `cargo test --all-targets`: exit code 0
  - `src/lib.rs`: 221 passed, 0 failed, 2 ignored
  - `src/main.rs`: 279 passed, 0 failed, 16 ignored
  - Total active tests: **500 passed, 0 failed**
- Wayland live visual appearance: **UNVERIFIED** (headless `TestAppContext` suite used).

---

## 5. Deviations & Remaining Issues

- **Deviation:** `Toggle` in GPUI Kit 0.11.0 derives its accessibility label from `.tooltip(...)` rather than exposing `.accessibility_label(...)`, and `DropdownMenuPopover<Button>` does not implement `Sizable`, so `toolbar-sort` and `Toggle`s remain on `ToolbarGroup::content(...)`.
- **Remaining:** Phases 2 and 3 pending.
