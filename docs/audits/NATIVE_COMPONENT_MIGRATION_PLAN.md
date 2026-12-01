# Yomu — Native GPUI Kit 0.11.0 Component Migration Plan

This roadmap prioritizes the findings from [NATIVE_COMPONENT_AUDIT.md](NATIVE_COMPONENT_AUDIT.md) into safe, incremental, verifiable phases.  
**Constraint:** Preserve all existing functionality, pure-props `src/ui/` boundaries, `v_virtual_list` performance, 1:1 trackpad gestures, and Wayland compatibility.

---

## Phase 1 — Accessibility & Native Control Semantics (Low Risk, High Impact)

**Goal:** Fix missing accessibility labels, toolbar sizing/roving-focus propagation, and `StatusBar` slot semantics without altering visual layout.

- **Exact Files Involved:**
  - `src/ui/toolbar.rs`
  - `src/ui/library_view.rs`
  - `src/ui/continue_reading.rs`
  - `src/app/views/shell.rs`
- **Changes:**
  1. `src/ui/toolbar.rs:254, 280`: Add `.accessibility_label(tooltip)` to `Toggle::new("grouping-mode-toggle")` and `Toggle::new("view-mode-toggle")`.
  2. `src/ui/toolbar.rs:173-237, 250-359`: Pass `Button` and `Toggle` directly to `ToolbarGroup::child(...)` (attaching `.debug_selector(...)` directly to the control or keeping selector parity for `src/tests.rs`) so `ToolbarGroup` invokes `prepare_for_toolbar()` and roving focus.
  3. `src/ui/library_view.rs:62-71, 504, 804`: Add `.accessibility_label(...)` (and `Role::ListItem` if supported on `Stateful<Div>`) to `library_poster_tile` in `render_book_card` and `render_folder_card`.
  4. `src/ui/continue_reading.rs:330`: Add `.accessibility_label(item.display_title)` to `ListItem` in the Up Next queue.
  5. `src/app/views/shell.rs:250-267`: Move `view_title` from `StatusBar::new().child(...)` to `StatusBar::new().left(...)`.
- **Dependencies:** None.
- **Risks:** UI integration tests in `src/tests.rs` that query `debug_selector`s (`select-all`, `unselect-all`, `select-remove`, `select-cancel`, `grouping-mode-toggle`, `view-mode-toggle`, `toolbar-sort`). Verify selector names remain identical.
- **Testing Requirements:** Full validation matrix (`fmt`, `check`, `clippy`, `cargo test --all-targets`).
- **Estimated Complexity:** Small (1–2 hours).

---

## Phase 2 — Empty State Consolidation & Sidebar Footer Refinement (Low Risk, Medium Impact)

**Goal:** Eliminate duplicated `Empty` state code and replace manual `h_flex` button content in `sidebar.rs` with native `SidebarMenuItem`.

- **Exact Files Involved:**
  - `src/ui/components.rs`
  - `src/ui/continue_reading.rs`
  - `src/app/views/library.rs`
  - `src/ui/sidebar.rs`
- **Changes:**
  1. Extract a shared `render_empty_library(id_prefix, title, desc, show_import_actions, radius, colors, on_import_files, on_import_folder)` helper in `src/ui/components.rs` using `gpui_kit::component::empty::*` and `Button`, replacing the duplicated blocks in `src/ui/continue_reading.rs:62-115` and `src/app/views/library.rs:297-387`.
  2. `src/ui/sidebar.rs:205-232`: Replace the manually laid-out `sidebar-settings-btn` (`Button` wrapping `h_flex()`) with `SidebarMenu::new().collapsed(props.collapsed).child(SidebarMenuItem::new("Settings").icon(...).on_click(...))`. Keep `sidebar-import-btn` as `Button::dropdown_menu_with_anchor` (since `SidebarMenuItem` lacks dropdown menu trigger support).
  3. `src/ui/components.rs:69-73, 101-121, 210-217`: Move `#[cfg(test)]`-only helpers (`inner_radius`, `segmented_button`, `search_shortcut_str`) into `#[cfg(test)] mod tests`.
- **Dependencies:** None.
- **Risks:** Ensure `sidebar-settings-btn` `debug_selector` and click behavior remain intact for `src/tests.rs`.
- **Testing Requirements:** Full validation matrix + verify collapsed & expanded sidebar rendering.
- **Estimated Complexity:** Small (2 hours).

---

## Phase 3 — Native `Breadcrumb` for Group Navigation & `Label` Typography Cleanup (Low-Medium Risk)

**Goal:** Adopt `gpui_kit::component::breadcrumb::Breadcrumb` for open series/folder groups and standardize raw text `div`s onto `Label`.

- **Exact Files Involved:**
  - `src/app/views/shell.rs`
  - `src/app/views/library.rs`
  - `src/ui/continue_reading.rs`
  - `src/ui/details.rs`
  - `src/ui/sidebar.rs`
- **Changes:**
  1. When `self.open_group.is_some()` in `AllManga`, render a compact `Breadcrumb` (`BreadcrumbItem::new("All Manga").on_click(exit_group)` + `BreadcrumbItem::new(group_name)`) at the top of the group view or in the toolbar/header.
  2. Replace raw `div().text_*().font_weight(...).text_color(...)` headings/subtitles in `src/ui/continue_reading.rs`, `src/ui/details.rs`, and `src/ui/sidebar.rs` with `Label::new(...)`.
- **Dependencies:** Phase 1.
- **Risks:** Ensure `Breadcrumb` does not shift `v_virtual_list` viewport height calculations unexpectedly in `src/app/views/library.rs`.
- **Testing Requirements:** Full validation matrix + group navigation & back-button tests.
- **Estimated Complexity:** Small–Medium (2–3 hours).

---

## Phase 4 — Reader Help Overlay (`Dialog` + `Table`) & Reader Header `Toolbar` (Medium Risk)

**Goal:** Retire the manual scrim/panel in `src/ui/overlays.rs:help_overlay` in favor of native `Dialog` + `Table`, and structure `reader_header` with `Toolbar`/`ToolbarGroup`.

- **Exact Files Involved:**
  - `src/ui/overlays.rs`
  - `src/ui/reader.rs`
  - `src/app/keybindings.rs`
  - `src/app/reader_controller.rs`
- **Changes:**
  1. Refactor `help_overlay` (`src/ui/overlays.rs:151-233`) to use `Table` (`TableHeader`, `TableHead`, `TableBody`, `TableRow`, `TableCell`) for shortcut rows, sharing the shortcut-formatting style of `src/ui/settings_view.rs:733-753`.
  2. Evaluate opening the `?` help modal via `window.open_dialog(...)` (or wrapping in `FocusTrapElement` if kept synchronous over the reader canvas) and verify `Esc` / `?` closes it cleanly and restores focus to `Yomu.focus_handle` without breaking Vim key routing.
  3. Wrap `reader_header` (`src/ui/reader.rs:295-506`) left/center/right control groups in `Toolbar` / `ToolbarGroup` while preserving the outer `group("reader-top")` hover-reveal container.
- **Dependencies:** None.
- **Risks:** `window.open_dialog` mutates `Root` dialog layer and steals focus; must verify `reader.show_help` state synchronization and headless test compatibility (`src/tests.rs`).
- **Testing Requirements:** Full validation matrix + reader `?` / `Esc` / Vim mode keyboard tests + `reader_header` hover/menu tests.
- **Estimated Complexity:** Medium (4–6 hours).

---

## Phase 5 — Optional Evaluation: `gpui_kit::component::setting::Settings` Adoption (Deferred / Architectural)

**Goal:** Re-evaluate migrating `src/ui/settings_view.rs` to `gpui_kit::component::setting::Settings`.

- **Exact Files Involved:** `src/ui/settings_view.rs`, `src/app/views/settings.rs`, `src/app/state.rs`
- **Trade-offs:**
  - `gpui_kit::component::setting::Settings` is a `RenderOnce` component in 0.11.0 with built-in search, `SettingPage`, `SettingGroup`, `SettingItem`, and `SettingField` (`bool`, `dropdown`, `element`).
  - However, it manages active tab selection internally via `SettingsState` (`window.use_keyed_state`) rather than `Yomu.settings_tab`, and `DropdownField<T>` requires `T: Into<SharedString> + From<SharedString>`.
  - Since `src/ui/settings_view.rs` already composes native `Sidebar`, `SidebarMenu`, `SidebarMenuItem`, `GroupBox`, `Separator`, `Switch`, `Table`, `Link`, and `Button::dropdown_menu_with_anchor`, migrating to `setting::Settings` is **deferred** unless Yomu wants built-in settings search or wishes to cede tab state ownership to `SettingsState`.
- **Estimated Complexity:** High (6–8 hours, requires test rewrites in `src/tests.rs`).
