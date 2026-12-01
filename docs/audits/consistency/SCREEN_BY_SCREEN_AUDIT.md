# Yomu — Screen-by-Screen Consistency Audit

**Audit Date:** 2026-11-30  
**Scope:** Independent audit of Main Window/Shell, Library, Continue Reading, Manga Details, Reader, and Settings.

---

## 1. Main Window & Shell (`src/main.rs`, `src/app/views/shell.rs`, `src/ui/sidebar.rs`, `src/ui/toolbar.rs`)

- **Structure:** Two-pane layout (`Sidebar` 240px + `Toolbar` 52px + `main-view-content` + optional `StatusBar`), wrapped in `image_cache(self.cover_cache)`.
- **Strengths:** Clean `EffectTransition` (140ms fade) on view switches; macOS traffic light clearance (`pl(px(80.))`); Linux CSD close button; responsive auto-collapse below `720px` width.
- **Issues Found:**
  - `BEH-01`: `sidebar-collections-bounce` omits `.scroll_wheel(false)` and has no `PlatformScrollController` momentum on Linux/Windows.
  - `DES-04`: `collections-sort-btn` hardcodes `22x22px` and `px(4.)` radius.
  - `ARCH-02`: `MainView::Settings` is wired in `shell.rs:258, 399` despite Settings opening as `Overlay::Settings`.

---

## 2. Library (`src/app/views/library.rs`, `src/ui/library_view.rs`)

- **Structure:** Virtualized grid/list (`v_virtual_list` + `ScrollBounce` + `vertical_scrollbar`), responsive column calculation (`compute_responsive_grid_scaled`), pinch-to-zoom card sizing, and empty/no-results states (`render_empty_library_state`).
- **Strengths:** `LibraryRowCache` + `CachedBookMeta`/`CachedFolderMeta` avoid per-frame allocations; `GroupSelectionState` handles partial vs full folder selection cleanly.
- **Issues Found:**
  - `DUP-01`: `render_book_card`, `render_book_list_row`, `render_folder_card`, `render_folder_list_row` duplicate subtitle formatting from `Cached*Meta` (and list folder rows don't singularize `"1 volume"`).
  - `DUP-02`: `render_all_manga_view` duplicates group/query filtering from `current_view_order_shared`.
  - `ARCH-05`: Passes `save_seq = 0` to `LibraryRowCache::is_valid`; `book_format_label` has a dead `"PDF"` branch.

---

## 3. Continue Reading (`src/app/views/continue_reading.rs`, `src/ui/continue_reading.rs`)

- **Structure:** Scrollable dashboard (`overflow_y_scrollbar`) with Hero card (`Progress`, `genre_tag`, primary CTA, More menu), Up Next queue (`ListItem`s), and Recently Added responsive grid.
- **Issues Found:**
  - `DES-05`: `hero-continue-btn` uses `ButtonRounded::Medium` and default size instead of `CONTROL_HEIGHT_PRIMARY` + `button_radius`.
  - `DUP-08`: `genres` only includes `series` (unlike `details.rs` which includes `series` + `kind_str`).

---

## 4. Manga Details (`src/app/views/details.rs`, `src/ui/details.rs`)

- **Structure:** Scrollable inspector (`overflow_y_scrollbar`) with Back button, 200x290 cover (`Skeleton` fallback), title/subtitle/tags, `Collapsible` synopsis, CTA row, underline `TabBar` (`Overview` / `Info`), `DescriptionList`, and `Progress` card.
- **Issues Found:**
  - `DES-02`: Hardcodes `.border_1()` on cover and cards instead of respecting `BorderSize` (`border_px`).
  - `DES-05`: `details-continue-btn` uses `ButtonRounded::Medium` instead of `button_radius`.

---

## 5. Reader (`src/ui/reader.rs`, `src/ui/reader_state.rs`, `src/app/reader_controller.rs`)

- **Structure:** Edge-to-edge canvas supporting single page, double spread (with mixed-source `SpreadPlan` & overrides), continuous vertical, and webcomics modes; autohiding 52px `reader_header`; floating `lateral_turners`; `ReaderScrollHandle` + `vertical_scrollbar`; `pill` HUD/info/Vim status; `help_overlay`.
- **Strengths:** Specialized zoom-at-cursor, drag pan, swipe gestures, and cancellation-safe background decode queue are well-isolated.
- **Issues Found:**
  - `NAT-01` / `BEH-05`: `help_overlay` is a custom scrim `div()` instead of `window.open_dialog`.
  - `BEH-03`: Tooltips on `reader_header` and `lateral_turners` show Vim keys (`J`/`K`) even when Vim mode is off, and `reader-fullscreen-toggle` omits `F`.
  - `DES-05`: `reader_header` buttons don't use `toolbar_icon_button`, and `lateral_turners` pass raw `radius` instead of `button_radius`.

---

## 6. Settings (`src/app/views/settings.rs`, `src/ui/settings_view.rs`)

- **Structure:** 6-tab split-pane preferences (`General`, `Appearance`, `Reader`, `Shortcuts`, `Advanced`, `About`) hosted in `SettingsModal` via `window.open_dialog`.
- **Issues Found:**
  - `BEH-01` (High): `settings-content-scroll` sets `.scroll_wheel(false)` even though `SettingsModal` renders in `Root`'s dialog layer outside `main-view-content` (`shell.rs` `on_scroll`).
  - `DES-01` (High): `settings.rs` passes `cx.theme().radius_lg`, while `settings_card`, `macos_dropdown_button`, `render_tab_advanced` buttons, and `render_tab_about` logo all hardcode `px(8.)`, `px(6.)`, and `px(10.)`.
  - `BEH-03` / `DUP-07`: `render_tab_shortcuts` diverges from `HELP` in `overlays.rs`.
  - `ARCH-03`: `theme_status` (custom theme load/error feedback) is never displayed in Appearance tab.
