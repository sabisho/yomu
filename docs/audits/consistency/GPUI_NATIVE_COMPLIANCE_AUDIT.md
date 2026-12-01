# Yomu — Native GPUI Kit Compliance Audit

**Audit Date:** 2026-11-30  
**Verified Toolkit Versions (`Cargo.lock`):**
- `gpui-kit = "0.11.0"`
- `gpui-component = "0.11.0"` (vendored in `vendor/gpui-component`, patched only in `src/scroll/scrollable.rs`)
- `gpui-base = "0.11.0"`
- `gpui-kit-assets = "0.11.0"`
- `gpui-fast = "0.1.19"`
- `gpui-pre = "0.3.14"`

*(Note: `AGENTS.md` Section 4 still mentions `0.9.0` / `0.1.13` as a stale doc string; `Cargo.toml`, `Cargo.lock`, and `docs/gpui-kit-reference.md` are on `0.11.0` / `0.1.19`.)*

---

## Classification Summary

| Classification | Count | Components |
|---|---|---|
| `NATIVE` | 22 | `Root`, `Sidebar`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem`, `Toolbar`, `ToolbarGroup`, `Button`, `Toggle`, `Input`, `DropdownMenu`, `PopupMenu`, `ContextMenuExt`, `ListItem`, `Checkbox`, `Switch`, `Progress`, `Skeleton`, `Tag`, `TabBar`, `DescriptionList`, `Collapsible`, `GroupBox`, `Separator`, `Table`, `Link`, `Spinner`, `Alert`, `Empty`, `StatusBar`, `Notification`, `Dialog`, `AlertDialog`, `Kbd`, `v_virtual_list`, `EffectTransition` |
| `REPLACE` | 1 | `help_overlay` (`src/ui/overlays.rs:152-250`) |
| `WRAPPER` | 6 | `toolbar_icon_button`, `pill`, `CollectionsBody`/`AppSidebarGroup`, `settings_card`/`settings_row`/`macos_dropdown_button`, `SettingsModal`, `ReaderScrollHandle` |
| `CUSTOM` | 6 | `render_reader` canvas, `PlatformScrollController`, `BoundedCoverCache`, `render_book_card`/`render_folder_card` (`library_poster_tile`), `view_back_swipe`, `shutdown-barrier` |
| `REVIEW` | 1 | `render_settings_view` vs `gpui_kit::component::setting::Settings` |

---

## Detailed Native Compliance Findings

### `NAT-01` (High) — `help_overlay` Reimplements `Dialog` Scrim, Occlusion, and Entrance Animation (`REPLACE`)
- **Location:** `src/ui/overlays.rs:152-250`
- **Current Implementation:** Manually constructs a full-screen `div().id("help-overlay-scrim-backdrop").absolute().size_full().occlude()`, attaches 4 pointer/scroll `stop_propagation()` handlers, computes scrim alpha with `overlay_shade`, and wraps the panel in two `EffectTransition`s.
- **Native GPUI Kit Equivalent:** `window.open_dialog(cx, ...)` (`gpui_kit::component::dialog::Dialog`), which is already used for `Settings`, `Properties`, and `Series` dialogs and provides built-in backdrop occlusion, entrance/exit animation, close button, and focus management.
- **Feasibility:** Directly feasible. Replacing `help_overlay` with `window.open_dialog` eliminates custom scrim code and unifies modal behaviour.

### `NAT-02` (Low) — `render_tab_shortcuts` & `help_overlay` Use `Tag::secondary` Instead of `Kbd` (`REVIEW`)
- **Locations:** `src/ui/settings_view.rs:750`, `src/ui/overlays.rs:199` vs `src/ui/toolbar.rs:138`
- **Native API (`vendor/gpui-component/src/kbd.rs`):** `Kbd::new(Keystroke)` renders a single `Keystroke`. Because Help/Settings display multi-key combinations (`"j or J or Space"`, `"m{a-z}"`), `Kbd` cannot render arbitrary prose strings without splitting into individual `Kbd` pills. Keeping `Tag` for multi-key prose or splitting single keystrokes into `Kbd` is a design choice (`REVIEW`).

### `NAT-03` (Low) — `macos_dropdown_button` vs `gpui_kit::component::select::Select` (`WRAPPER`)
- **Location:** `src/ui/settings_view.rs:242-272`
- **Assessment:** `Select` in GPUI Kit 0.11.0 is stateful (`Entity<SelectState<D>>`), whereas `render_settings_view` is a stateless pure-props function. `macos_dropdown_button` wraps `Button::dropdown_menu_with_anchor` + `PopupMenuItem` (already documented in `docs/gpui-kit-reference.md` Section 3.1). Keeping it as a `WRAPPER` is justified unless Settings is refactored to hold `Entity` state.

### `NAT-04` (Low) — Custom `render_settings_view` vs `gpui_kit::component::setting::Settings` (`REVIEW`)
- **Location:** `src/ui/settings_view.rs:46-240` vs `vendor/gpui-component/src/setting/settings.rs`
- **Capabilities:** GPUI Kit 0.11.0 provides `Settings`, `SettingPage`, `SettingGroup`, `SettingItem`, and `SettingField`.
- **Assessment:** Yomu's `render_settings_view` already uses native `Sidebar`, `GroupBox`, `Separator`, `Switch`, `Table`, `Link`, `Tag`, and `Button`, and additionally includes custom `Shortcuts` table and `About` hero/tech-grid tabs. Migrating to `gpui_kit::component::setting::Settings` is optional (`REVIEW`) and would require verifying whether `About` and `Shortcuts` layouts fit `SettingPage` cleanly.

### `NAT-05` (Medium) — `ScrollBounce` / `overflow_y_scrollbar` Configuration Inconsistency (`WRAPPER` / Usage Bug)
- **Locations:** `src/app/views/shell.rs:126-132`, `src/app/views/library.rs:718-730`, `src/ui/settings_view.rs:132-135`
- **Details:** `vendor/gpui-component/src/scroll/scrollable.rs` is specifically patched by Yomu (`YOMU_PATCHES.md`) to add `.track_scroll(&ScrollHandle)` and `.scroll_wheel(bool)`. `library.rs`, `continue_reading.rs`, `details.rs`, and `settings_view.rs` pass `.scroll_wheel(false)`, whereas `shell.rs` (`sidebar-collections-bounce`) omits `.scroll_wheel(false)`, and `settings_view.rs` runs inside a modal dialog where `shell.rs`'s `on_scroll` never receives its events (`BEH-01`).

### `NAT-06` (Justified `CUSTOM`) — `PlatformScrollController` (`src/ui/scroll.rs`)
- **Details:** Required on Linux (Wayland/X11) and Windows because GPUI does not synthesize inertial `ScrollEvent`s after trackpad release. Acts as a no-op on macOS. Must remain `CUSTOM` until upstream GPUI adds Linux/Windows kinetic scrolling.

### `NAT-07` (Justified `CUSTOM`) — `ReaderScrollHandle` & `render_reader` Canvas (`src/ui/reader.rs`)
- **Details:** Reader continuous mode virtualizes variable-height manga pages with zoom-at-cursor, horizontal panning, and page-boundary transitions. `ReaderScrollHandle` implements GPUI Kit's `ScrollbarHandle` trait so the scrollbar itself is `NATIVE` (`vertical_scrollbar`).

### `NAT-08` (Justified `CUSTOM`) — `library_poster_tile` (`render_book_card` / `render_folder_card`)
- **Details:** GPUI Kit 0.11.0 has no comic cover card with overlaid format `Tag`, selection `Checkbox`, selection tint, and page-count pill. Uses native `Skeleton`, `Tag`, `Checkbox`, `Label`, and `Progress` inside a `div()`.
