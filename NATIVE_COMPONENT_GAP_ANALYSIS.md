# Yomu — GPUI Kit 0.11.0 Gap Analysis & Semantic Constraints

This document records verified capabilities missing from `gpui-kit = "0.11.0"` (`vendor/gpui-component`), explains where custom GPUI implementations remain justified, and explicitly lists components that **must not** be forced into inappropriate semantic roles.

---

## 1. Verified Gaps in GPUI Kit 0.11.0

### 1.1 Compound / Multi-Key Shortcut Badges in `Kbd`
- **Location:** `vendor/gpui-component/src/kbd.rs:12-40`
- **Gap:** `Kbd::new(stroke: Keystroke)` stores a single `gpui::Keystroke`. It cannot render multi-key sequences (`"gg / G"`, `"[N]G"`), alternatives (`"j, k, h, l / Arrows"`), or range notation (`"m{a-z} / '{a-z}"`).
- **Yomu Impact:** `src/ui/overlays.rs:187` (`help_overlay`) and `src/ui/settings_view.rs:750` (`render_tab_shortcuts`) must use `Tag::secondary()` for compound shortcut strings, reserving `Kbd` for single atomic keystrokes like `⌘K`/`Ctrl+K` in `src/ui/toolbar.rs:135`.

### 1.2 Auto-Filling Responsive Aspect-Ratio Grid Container
- **Location:** `vendor/gpui-component/src/grid_layout.rs`
- **Gap:** GPUI Kit 0.11.0 provides flexbox (`h_flex`, `v_flex`) and fixed-track `grid_layout`, but no CSS `repeat(auto-fill, minmax(min_w, 1fr))` container with dynamic column calculation, aspect-ratio cover heights, and continuous pinch-zoom scaling.
- **Yomu Impact:** `compute_responsive_grid_scaled` (`src/ui/components.rs:154-200`) and `v_virtual_list` row chunking (`src/app/views/library.rs:583-590`) remain justified custom layout logic.

### 1.3 Media Poster Card Component
- **Gap:** GPUI Kit 0.11.0 has no dedicated media/poster card component combining an aspect-ratio cover image, `Skeleton` placeholder, corner `Tag` overlays, selection `Checkbox`, and bottom `Progress` bar.
- **Yomu Impact:** `library_poster_tile` (`src/ui/library_view.rs:62-71`) composing `Skeleton`, `Tag`, `Checkbox`, `Label`, and `Progress` is the correct native composition.

### 1.4 Cross-Platform Trackpad Momentum Scrolling
- **Location:** `src/ui/scroll.rs:1-42`
- **Gap:** GPUI (`gpui-fast = 0.1.19`) relies on AppKit for inertial `ScrollEvent`s on macOS and does not synthesize trackpad momentum on Linux (Wayland/X11) or Windows.
- **Yomu Impact:** `PlatformScrollController` (`src/ui/scroll.rs`) remains necessary on Linux/Windows and acts as a pass-through on macOS.

### 1.5 Proximity-Based Autohiding Reader Overlays
- **Gap:** No native `HoverEdge` or proximity-autohide floating toolbar/chevron container exists in GPUI Kit 0.11.0.
- **Yomu Impact:** `reader_header` and `lateral_turners` (`src/ui/reader.rs:243-591`) remain justified custom hover-group containers composed of native `Button`, `Icon`, `Label`, and `Tag` controls.

### 1.6 `SidebarMenuItem` Dropdown Menu Trigger
- **Location:** `vendor/gpui-component/src/sidebar/menu.rs:95-249`
- **Gap:** `SidebarMenuItem` supports `.on_click(...)` and `.context_menu(...)` (right-click), but does **not** implement `DropdownMenu` (left-click anchored `PopupMenu`).
- **Yomu Impact:** The `Import` button in `src/ui/sidebar.rs:164-203` must remain a `Button` with `.dropdown_menu_with_anchor(Anchor::BottomLeft, ...)`.

### 1.7 Stateless Enum `Select` Component
- **Location:** `vendor/gpui-component/src/select.rs:127-160`
- **Gap:** `Select` requires a persistent `Entity<SelectState<D>>` where `D: SearchableListDelegate`, designed for searchable/large option lists.
- **Yomu Impact:** For small static enum pickers (Page Layout, Reading Direction, Thumbnail Size, Corner Rounding, Border Size) in pure-props views (`src/ui/settings_view.rs:242-272`, `src/ui/reader.rs:369-495`), `Button::dropdown_menu_with_anchor` + `PopupMenuItem` is the idiomatic, zero-entity pattern.

---

## 2. Components That Must NOT Be Used for Particular Roles

| GPUI Kit Component | Role It Must NOT Be Used For | Why It Is Semantically Wrong |
|---|---|---|
| `Attachment` (`attachment.rs`) | Manga covers or library thumbnails | Designed for chat message file/image attachments with download/preview affordances, not media library poster tiles. |
| `Avatar` (`avatar.rs`) | Manga covers or folder icons | Designed for circular/rounded user profile portraits with initials fallback. |
| `Badge` (`badge.rs:32-166`) | Inline metadata pills or sidebar count pills | `Badge` renders an `absolute`-positioned corner overlay dot/number on top of a child element (e.g., notification bell count). Inline pills (`stat_badge`, `genre_tag`, `book_format_label`) should continue using `Tag`. |
| `DataTable` (`table/data_table.rs`) | Library List View or Grid View | `DataTable` is a multi-column spreadsheet/grid with resizable column headers, unsuitable for Yomu's rich thumbnail + progress bar + status tag `ListItem` rows. |
| `GridLayout` (`grid_layout.rs`) | Library cover gallery | `GridLayout` is a fixed-column layout container without virtualization (`v_virtual_list`) or dynamic `auto-fill` column calculation. |
| `GroupBox` (`group_box.rs`) | Interactive clickable book/folder cards | `GroupBox` is a static, non-interactive section container for grouping form/settings rows (`settings_card`). |
| `SidebarHeader` (`sidebar/header.rs:93-100`) | Static non-interactive "YOMU" brand header | `SidebarHeader` applies interactive hover and `selected` accent backgrounds (`sidebar_accent`), intended for clickable workspace/account switchers. |
| `Carousel` (`carousel.rs`) | Manga page reader canvas | `Carousel` is a generic slide widget without dual-spread pairing, RTL reversal, fit modes, zoom-at-cursor, or 1:1 trackpad swipe physics. |
| `Pagination` (`pagination.rs`) | Manga page turning | `Pagination` is a numbered page-button strip for web tables, not an edge-to-edge manga reader. |

---

## 3. Potential Future Improvements (GPUI Kit 0.12.0+)

1. **Doc Correction (`docs/gpui-kit-reference.md` §5 #5):** Update the note on `gpui_kit::component::setting::Settings` — in 0.11.0 it is `RenderOnce` (using `window.use_keyed_state`), though it still owns tab state internally rather than accepting an external `SettingsTab` prop.
2. **Inline `Kbd` Sequences:** If upstream `Kbd` adds multi-keystroke or string-label support, migrate `help_overlay` and `render_tab_shortcuts` from `Tag::secondary()` to `Kbd`.
3. **Native Linux/Windows Momentum:** Retire `PlatformScrollController` (`src/ui/scroll.rs`) once upstream `gpui-fast` synthesizes inertial `ScrollEvent`s on Wayland/X11 and Windows.
