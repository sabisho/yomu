# Yomu — Complete UI Component Inventory

**Audit Date:** 2026-11-30  
**Toolkit Baseline:** `gpui-kit = "0.11.0"` (`gpui-component = "0.11.0"` vendored in `vendor/gpui-component`, `gpui-base = "0.11.0"`, `gpui-kit-assets = "0.11.0"`, `gpui-fast = "0.1.19"`, `gpui-pre = "0.3.14"`)  
**Scope:** All UI entry points, presentation modules (`src/ui/`), and view adapters (`src/app/views/`, `src/main.rs`, `src/app/actions.rs`).

---

## 1. Main Application Window & Shell

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `Yomu::render` | `src/main.rs:821-944` | Root window render, frame clock, texture GC, key/drop dispatch, shutdown barrier | Native GPUI `Render` + custom `shutdown-barrier` `div().occlude()` | `shutdown-barrier` is justified (`CUSTOM`) for 4-tier quit isolation. |
| `gpui_kit::component::Root` | `src/main.rs:1175` | Root GPUI Kit host for dialogs, sheets, notifications, and popovers | `NATIVE` (`gpui_kit::component::Root`) | Required by GPUI Kit 0.11.0. |
| `Yomu::render_two_pane_shell` | `src/app/views/shell.rs:21-547` | Two-pane desktop shell (sidebar + toolbar + content + status bar + back-swipe) | `NATIVE` (`image_cache`, `StatusBar`, `EffectTransition`) + custom `view_back_swipe` | `view_back_swipe` is specialized trackpad back-navigation (`CUSTOM`). |
| `StatusBar` | `src/app/views/shell.rs:371-388` | Bottom status bar showing current view title and item/selection count | `NATIVE` (`gpui_kit::component::status_bar::StatusBar`) | Cleanly gated by `settings.show_status_bar`. |

---

## 2. Sidebar & Navigation

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `render_sidebar` | `src/ui/sidebar.rs:140-392` | Persistent 240px left navigation sidebar with header, sections, collections, footer | `NATIVE` (`Sidebar`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem`, `Button`) | Uses `SidebarCollapsible::Offcanvas`. |
| `CollectionsBody` / `AppSidebarGroup` | `src/ui/sidebar.rs:51-137` | Adapts virtualized collections list into `SidebarGroup` (`Collapsible` + `SidebarItem`) | `WRAPPER` | Thin adapter required because `SidebarGroup` requires `Collapsible + SidebarItem`. |
| Virtualized Collections List | `src/app/views/shell.rs:40-139` | Virtualized list of series/directory collections in sidebar | `NATIVE` (`v_virtual_list`, `SidebarMenuItem`, `ScrollBounce`, `vertical_scrollbar`) | **Inconsistency (`BEH-01`):** `ScrollBounce` lacks `.scroll_wheel(false)` unlike `library.rs`. |
| `collections-sort-btn` | `src/ui/sidebar.rs:266-289` | Sort dropdown for sidebar collections | `NATIVE` (`Button` + `DropdownMenu`) | **Design deviation (`DES-04`):** Hardcodes `px(22.)` and `px(4.)` radius. |
| `sidebar-import-btn` / `sidebar-settings-btn` | `src/ui/sidebar.rs:310-378` | Sidebar footer Import dropdown and Settings button | `NATIVE` (`Button` + `DropdownMenu`) | Adapts collapsed vs expanded states cleanly. |

---

## 3. Toolbars & Headers

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `render_main_toolbar` | `src/ui/toolbar.rs:51-373` | 52px main pane header with sidebar toggle, back button, search, view toggles, sort, CSD close | `NATIVE` (`Toolbar`, `ToolbarGroup`, `Input`, `Kbd`, `Toggle`, `Button`, `DropdownMenu`) | Uses `div()` wrapper around `Input` for custom border/surface alpha (`0.6`). |
| `toolbar_icon_button` | `src/ui/components.rs:79-96` | Shared 28x28px ghost icon button builder with clamped radius & tooltip | `WRAPPER` (`Button`) | Canonical toolbar icon button; **not** used by `reader_header` (`DES-05`). |
| `reader_header` | `src/ui/reader.rs:244-519` | Autohiding 52px reader top bar (Library back, title, prev/next, page pill, layout/fit menus, fullscreen) | `NATIVE` (`Toolbar`, `ToolbarGroup`, `Button`, `Tag`, `DropdownMenu`) + custom hover group | Does not use `toolbar_icon_button`; mixes `.child()` and `.content()` sizing (`DES-05`). |

---

## 4. Library Views, Cards & Lists

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `Yomu::render_all_manga_view` | `src/app/views/library.rs:326-732` | Virtualized grid/list library and open-group view | `NATIVE` (`v_virtual_list`, `ScrollBounce`, `vertical_scrollbar`) | Duplicates group/query filtering from `current_view_order_shared` (`DUP-02`). |
| `render_book_card` | `src/ui/library_view.rs:527-680` | Poster tile for book in grid mode (cover, format tag, selection check, page pill, progress) | `CUSTOM` (`library_poster_tile` `div()`) + `NATIVE` (`Skeleton`, `Tag`, `Checkbox`, `Label`, `Progress`) | Justified (`CUSTOM`): GPUI Kit has no comic poster tile with overlaid badges. Duplicates subtitle formatting (`DUP-01`). |
| `render_folder_card` | `src/ui/library_view.rs:835-980` | Poster tile for series/directory group in grid mode | `CUSTOM` (`library_poster_tile` `div()`) + `NATIVE` (`Skeleton`, `Tag`, `Checkbox`, `Label`) | Duplicates subtitle formatting (`DUP-01`). |
| `render_book_list_row` | `src/ui/library_view.rs:683-832` | List row for book in list mode | `NATIVE` (`ListItem`, `Checkbox`, `Skeleton`, `Tag`, `Progress`, `Label`) | Duplicates subtitle formatting (`DUP-01`). |
| `render_folder_list_row` | `src/ui/library_view.rs:983-1106` | List row for series/directory group in list mode | `NATIVE` (`ListItem`, `Checkbox`, `Skeleton`, `Tag`, `Icon`, `Label`) | Duplicates subtitle formatting (`DUP-01`). |
| `render_continue_reading_view` | `src/ui/continue_reading.rs:47-402` | Dashboard with Hero card, Up Next queue, and Recently Added grid | `NATIVE` (`overflow_y_scrollbar`, `Progress`, `ListItem`, `Button`, `Label`, `DropdownMenu`) | Hero card uses custom `div()` layout (`CUSTOM`); Up Next uses `ListItem`. |
| `render_manga_details` | `src/ui/details.rs:40-396` | Manga inspector screen with cover, collapsible synopsis, tabs, metadata grid, progress | `NATIVE` (`overflow_y_scrollbar`, `Collapsible`, `TabBar`, `DescriptionList`, `Progress`, `Skeleton`, `Button`) | Hardcodes `.border_1()` instead of `border_px` (`DES-02`). |

---

## 5. Reader Interface & Overlays

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `render_reader` | `src/ui/reader.rs:620-1050` | Edge-to-edge reader canvas (single, double spread, continuous, webcomics, swipe, drag, zoom) | `CUSTOM` canvas + `NATIVE` (`Spinner`, `Alert`, `Tag`, `vertical_scrollbar`) | Core domain canvas (`CUSTOM`). |
| `lateral_turners` | `src/ui/reader.rs:522-602` | Floating left/right 40x40px page-turn chevron buttons on hover | `NATIVE` (`Button`) inside hover `div()` | Hardcodes `px(40.)` and `px(72.)` hover zones (`DES-05`). |
| `ReaderScrollHandle` | `src/ui/reader.rs:117-145` | Adapts continuous reader `off.1` to GPUI Kit `ScrollbarHandle` | `WRAPPER` (`ScrollbarHandle`) | Justified (`CUSTOM`/`WRAPPER`): reader manages virtualized page geometry. |
| `pill` | `src/ui/components.rs:298-302` | Centered floating HUD / info / Vim status pill | `WRAPPER` (`Tag::secondary()`) | Thin centered wrapper around `Tag`. |

---

## 6. Settings Screen

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `SettingsModal` | `src/main.rs:63-81` | Wrapper entity rendering `render_settings_content` inside `open_dialog` | `WRAPPER` (`Render`) | Hardcodes `w(px(838.)).h(px(518.))` inside `w(px(840.)).h(px(520.))` dialog. |
| `render_settings_view` | `src/ui/settings_view.rs:46-196` | 6-tab split-pane preferences UI | `NATIVE` (`Sidebar`, `SidebarMenu`, `GroupBox`, `Separator`, `Switch`, `Table`, `Link`, `Tag`, `Button`, `overflow_y_scrollbar`) | **Review (`NAT-04`):** GPUI Kit 0.11.0 has `gpui_kit::component::setting::Settings`, though Yomu uses custom `GroupBox` + `settings_row` + `macos_dropdown_button`. |
| `settings_card` / `settings_row` / `settings_divider` | `src/ui/settings_view.rs:198-240` | Visual card, row, and divider helpers for Settings | `WRAPPER` (`GroupBox`, `Separator`) | Hardcodes `.rounded(px(8.))` ignoring `props.radius` (`DES-01`). |
| `macos_dropdown_button` | `src/ui/settings_view.rs:242-272` | Stateless dropdown selector button for Settings | `WRAPPER` (`Button` + `DropdownMenu`) | Hardcodes `.rounded(ButtonRounded::Size(px(6.)))` (`DES-01`). |

---

## 7. Dialogs, Popovers, Menus & Alerts

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `show_confirm_alert_on_window` | `src/app/actions.rs:568-631` | Confirmation prompts (remove, reset, clear cache, force quit) | `NATIVE` (`window.open_alert_dialog`) | Synchronized manually with `self.overlay = Some(Overlay::Confirm(...))` (`ARCH-01`). |
| `open_series_dialog` | `src/app/actions.rs:139-261` | Edit/assign series name dialog | `NATIVE` (`window.open_dialog`, `Input`) | Synchronized manually with `Overlay::Series` (`ARCH-01`). |
| `open_properties_dialog` | `src/app/actions.rs:501-566` | Read-only book metadata dialog | `NATIVE` (`window.open_dialog`, `DescriptionList`) | Synchronized manually with `Overlay::Properties` (`ARCH-01`). |
| `show_settings_dialog_on_window` | `src/main.rs:300-332` | Hosts `SettingsModal` in a modal dialog | `NATIVE` (`window.open_dialog`) | Synchronized manually with `Overlay::Settings` (`ARCH-01`, `ARCH-02`). |
| `help_overlay` | `src/ui/overlays.rs:152-250` | Reader `?` keyboard shortcuts modal | `CUSTOM` (manual scrim `div().occlude()` + `EffectTransition` + `Table` + `Tag`) | **Replace (`NAT-01`):** Duplicates modal scrim/focus/animation instead of `window.open_dialog` + `Kbd`. |
| Context & Dropdown Menus | `src/app/actions.rs:25-137`, `src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/reader.rs`, `src/ui/settings_view.rs` | Right-click book/group menus and toolbar/settings dropdowns | `NATIVE` (`PopupMenu`, `DropdownMenu`, `ContextMenuExt`) | `append_book_menu_entries` drops `item.danger` (`ARCH-03`). |
| Notifications / Toasts | `src/main.rs:186-212` | Discrete status feedback toasts | `NATIVE` (`window.push_notification(Notification::info(...))`) | **Dead state (`ARCH-03`):** `self.toast` is written but never rendered. |

---

## 8. Scrollbars, Loading, Error & Empty States

| Component / Function | Location | Purpose | Implementation Type | Consolidation / Notes |
|---|---|---|---|---|
| `PlatformScrollController` | `src/ui/scroll.rs:53-228` | Cross-platform trackpad kinetic inertia on Linux/Windows | `CUSTOM` | Justified (`CUSTOM`) per `scroll.rs` until GPUI dispatches native Linux/Windows inertia. |
| `render_empty_library_state` | `src/ui/components.rs:101-162` | Empty library / no search results view with optional import CTAs | `NATIVE` (`Empty`, `EmptyHeader`, `EmptyMedia`, `EmptyTitle`, `EmptyDescription`, `EmptyContent`, `Button`) | Shared between `library.rs` and `continue_reading.rs`. |
| `details` "Manga Not Found" | `src/app/views/details.rs:21-48` | Empty state when book ID is missing | `NATIVE` (`Empty`) | Appropriate local `Empty` usage. |
| `reader_loading` / `reader_error` / `reader_page_error` | `src/ui/reader.rs:181-240` | Reader loading spinner and error alerts | `NATIVE` (`Spinner`, `Alert`) | Consistent native usage. |
| `BoundedCoverCache` | `src/ui/cover_cache.rs:25-221` | 256-entry LRU `ImageCache` with explicit `drop_image` eviction | `CUSTOM` (`impl ImageCache`) | Justified (`CUSTOM`) to bound cover texture memory. |
