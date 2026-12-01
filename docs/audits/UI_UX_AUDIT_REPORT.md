# Yomu UI/UX Consistency, Correctness & Native Component Audit Report

**Toolkit Baseline:** `gpui-kit = "=0.11.0"` (`gpui-component = 0.11.0`, `gpui-fast = 0.1.13` / `gpui-fast-linux = 0.1.13`).

---

## 1. Issues Discovered & Root Causes

1. **Reader Top Toolbar Disappearing While Layout / Fit Dropdown Is Open (`src/ui/reader.rs`):**
   - **Root cause:** `reader_header` relied solely on `.group_hover("reader-top", |s| s.opacity(1.0)).opacity(0.0)` inside an `h(px(56.))` hover zone. `DropdownMenuPopover` (`gpui-component` 0.11.0) renders its `PopupMenu` in an overlay layer outside `reader-top-hover-area`. Moving the pointer down into the open menu immediately exited the hover area, causing the toolbar to fade to `opacity(0.0)` while the dropdown remained open and detached.
2. **Inconsistent Toolbar Icon Sizing (`src/ui/toolbar.rs`):**
   - **Root cause:** `view-mode-toggle` passed `.icon(icon)` directly instead of `.icon(control_icon(icon))`, unlike `grouping-mode-toggle`, `toolbar-sort`, and the selection action buttons which all use `ICON_SIZE_STANDARD` (`16px`).
3. **Outdated / Mode-Insensitive Shortcuts Copy in Settings (`src/ui/settings_view.rs`):**
   - **Root cause:** `render_tab_shortcuts` displayed `"s"` for `Cycle Spread Override` even when `vim_mode == true` (where `"s"` is Fit Width and `"zs"` is Cycle Spread Override), and omitted `Cycle Fit Mode` (`Tab`).
4. **Synopsis Toggle Button Alignment (`src/ui/details.rs`):**
   - **Root cause:** The synopsis `flex_col()` container omitted `.items_start()`, allowing `toggle-synopsis-btn` to stretch rather than align cleanly to the left edge.
5. **Empty "Continue Reading" Header When No Books Are In Progress (`src/ui/continue_reading.rs`):**
   - **Root cause:** When `props.hero.is_none() && props.queue.is_empty()` (library has only unread books), the `"Continue Reading"` section header still rendered an empty row above `"Recently Added"`.

---

## 2. Native GPUI Kit 0.11.0 Component Audit

- **Already Native:** Yomu already uses `gpui-kit = 0.11.0` (`gpui-component = 0.11.0`) native components across its surfaces: `Button`, `DropdownMenu` (`DropdownMenuPopover`, `PopupMenuItem`), `ContextMenuExt`, `Input` (`InputState`), `Kbd`, `Switch`, `Checkbox`, `Progress`, `Spinner`, `Sidebar` (`SidebarCollapsible::Offcanvas`, `SidebarMenu`, `SidebarMenuItem`), `StatusBar`, `TabBar`/`Tab`, `DescriptionList`, `Empty`, `GroupBox`, `Separator`, `Table`, `Tag`, `ListItem`, `ScrollableElement`, `Dialog` (`WindowExt::open_dialog`), and `EffectTransition`.
- **Native API Adoption (`DropdownMenuPopover::on_open_change`):** Used `gpui-component 0.11.0`'s native `DropdownMenuPopover::on_open_change` callback on `reader-layout-toggle` and `reader-fit-toggle` to track open dropdown state without custom popover reimplementation.
- **Intentional Custom Elements Retained:**
  - `help_overlay` (`src/ui/overlays.rs`): Retained as a `reader.show_help`-driven modal scrim (with `.occlude()` and pointer/scroll `stop_propagation()`) to preserve existing reader-scoped state and test contracts.
  - `toolbar.rs` search bar wrapper: Retained for translucent `with_alpha(colors.surface, 0.6)` styling around `Input::new(input).bordered(false)`.

---

## 3. UI/UX Improvements Implemented

- **Reader Header Dropdown Pinning (`src/ui/reader.rs`, `src/app/state.rs`, `src/app/reader_controller.rs`, `src/main.rs`):**
  - Added `reader_header_menu_mask: u8` on `Yomu` (reset in `cleanup_current_reader()`), `header_menu_open: bool` in `ReaderProps`, and `on_menu_open_change(bit, open, window, cx)` wired to `DropdownMenuPopover::on_open_change` on both `reader-layout-toggle` and `reader-fit-toggle`.
  - `reader_header` stays at `.opacity(1.0)` while either dropdown is open and returns to hover-reveal when closed.
- **Toolbar Icon Consistency (`src/ui/toolbar.rs`):** Standardized `view-mode-toggle` to `control_icon(icon)` (`16px`).
- **Settings Shortcuts Accuracy (`src/ui/settings_view.rs`):** Added `("Cycle Fit Mode", "Tab")` and made `Cycle Spread Override` show `"zs"` in Vim mode and `"s"` in non-Vim mode.
- **Details & Continue Reading Polish (`src/ui/details.rs`, `src/ui/continue_reading.rs`):** Left-aligned `toggle-synopsis-btn` with `.items_start()` and hid the `"Continue Reading"` section when both `hero` and `queue` are empty.

---

## 4. Files Modified

- `src/app/state.rs`
- `src/app/reader_controller.rs`
- `src/main.rs`
- `src/ui/reader.rs`
- `src/ui/toolbar.rs`
- `src/ui/settings_view.rs`
- `src/ui/details.rs`
- `src/ui/continue_reading.rs`
- `UI_UX_AUDIT_REPORT.md` (new report)

---

## 5. Tests & Validation Results

Added regression coverage in `src/app/reader_controller.rs` (`test_goto_same_page_scroll_count_and_pinch_persistence`) verifying `reader_header_menu_mask` state and cleanup on book close.

All validation commands ran inside `devenv shell` after the final code edit and exited with code `0`:

| Command | Result |
| --- | --- |
| `devenv shell cargo fmt --all -- --check` | Passed (exit code `0`) |
| `devenv shell cargo check --all-targets` | Passed (exit code `0`) |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | Passed (exit code `0`) |
| `devenv shell cargo test --all-targets` | Passed: **198 passed, 0 failed, 2 ignored** (lib); **266 passed, 0 failed, 16 ignored** (bin) — **464 active tests passing** |

---

## 6. Remaining Issues & Platform-Specific Limitations

- **Headless Test Scope:** `gpui_kit::TestAppContext` validates state, layout, and event dispatch, but live Wayland/macOS/Windows compositor rendering, hover-reveal visual transitions, and popover visual alignment remain **UNVERIFIED** without a live GUI session.
- **Hover-to-Open Reader Header on Touch-Only Displays:** `reader_header` uses hover (`group_hover("reader-top", ...)`) plus `header_menu_open` pinning; touch-only environments without hover events would require a tap-to-toggle header gesture if targeted in the future.
