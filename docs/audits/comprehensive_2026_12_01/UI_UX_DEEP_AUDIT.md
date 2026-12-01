# Yomu — Complete UI/UX Deep Audit

**Scope:** Every screen, component, overlay, dialog, menu, toolbar, and interaction across `src/ui/`, `src/app/views/`, `src/app/keybindings.rs`, `src/app/actions.rs`, and `src/main.rs`.

---

## 1. Status of Prior UX Audit Items (`9ef3be0`)

| Prior Item | Current Status at `b5a740d` | Remaining Gaps |
|---|---|---|
| Mode-aware `?` Help Overlay | **Partially fixed** (`help_sections(vim_mode)` adapts) | Missing `max_h`/scroll (`AUDIT-043`), `app_shortcuts` omits library nav (`AUDIT-049`), footer Close soft-locks `overlay` (`AUDIT-007`) |
| Library Keyboard Navigation (`Arrows`, `hjkl`, `Enter`, `x`) | **Partially fixed** in `AllManga` | Dead in `ContinueReading` (`AUDIT-041`), focus ring vanishes on selected list rows (`AUDIT-042`) |
| Safe Volume Navigation (`[` / `]`) & Removal Reconciliation | **Mostly fixed** | `Details` removal jumps to `AllManga` instead of `navigate_back` (`AUDIT-082`), `step_volume` lacks cancel token (`AUDIT-027`) |
| Settings, Details, Toolbar & Sidebar Refinements | **Partially fixed** | `Details` unreachable from Library (`AUDIT-008`), Settings opens on `Appearance` (`AUDIT-077`), duplicate `continuous` (`AUDIT-047`), no tab scroll reset (`AUDIT-051`) |

---

## 2. Screen-by-Screen & Interaction Inventory

### A. Navigation Shell & Sidebar (`src/ui/sidebar.rs`, `src/app/views/shell.rs`)
- **Empty & Error States:** Good (`Empty` component when library is empty; toast feedback for missing files).
- **Defects:**
  - `AUDIT-046` (Medium): `self.importing` and `self.imported_count` are never rendered in the sidebar or status bar — users get no spinner/progress during slow imports.
  - `AUDIT-050` (Medium): `collections_max_h = (vp_h - 321.0).max(96.0)` overflows `360px` minimum window height; `ensure_sidebar_collections_cache` hardcodes `px(216.)` width even in full-width narrow drawer.
  - `AUDIT-078` (Low): Status bar shows total `all_manga_count` instead of filtered match count when `search_query` is active.
  - `AUDIT-053` (Medium): Under Wayland CSD fallback (`is_client_decorated`), no `WindowControlArea::Drag` region exists on toolbar/sidebar.

### B. Toolbar & Search (`src/ui/toolbar.rs`, `src/app/state.rs`, `src/app/keybindings.rs`)
- **Defects:**
  - `AUDIT-009` (High): Mouse-clicking `main-search-input` leaves `search_active == false` (`InputEvent::Focus`/`Blur` not subscribed). Pressing `Esc` exits `open_group` instead of clearing search; clicking inside search while `search_active == true` triggers root `on_mouse_down` -> `deactivate_search` and steals focus.
  - `AUDIT-044` (Medium): On `480px–600px` narrow windows, search input squishes behind `Kbd("Ctrl+K")` and the selection toolbar (`"N selected"`, `"Select all"`, `"Remove"`, `"Cancel"`) overflows horizontally.
  - `AUDIT-083` (Low): `select-all` and `unselect-all` buttons lack `.accessibility_label(...)`.

### C. Continue Reading Dashboard (`src/ui/continue_reading.rs`, `src/app/views/continue_reading.rs`)
- **Defects:**
  - `AUDIT-041` (Medium): `on_library_key` ignores `MainView::ContinueReading` (`Enter`/arrows do nothing despite Shortcuts advertising `Enter`); `selection` from `AllManga` bleeds into `recent_cards` and keeps selection bar visible.
  - `AUDIT-048` (Medium): Hero card button says `"Continue Reading"` even for `opened == false` books; `hero.genres` is populated with `book.series` instead of `book.metadata.genres`; Hero/Queue covers lack placeholder/loading fallback and Queue items lack right-click context menu.

### D. Library Grid / List & Groups (`src/ui/library_view.rs`, `src/app/views/library.rs`)
- **Defects:**
  - `AUDIT-001` (Critical): Unconditional `Skeleton::new()` behind every card/row drives an infinite 60–240 Hz idle render loop.
  - `AUDIT-042` (Medium): Focus border is suppressed when `is_selected` in list mode (`.when(is_focused && !is_selected, ...)`), and uses near-identical `colors.accent` border in grid mode.
  - `AUDIT-023` (Medium): `selected_ids()` filters against `current_view_order_shared()` while toolbar shows global `selection.len()`.
  - `AUDIT-025` (Medium): Right-click "Open Series" calls `enter_group` without stripping `"series:"` / `"directory:"`.
  - `AUDIT-083` (Low): Directory-based groups are badged `"SERIES"` instead of `"FOLDER"`.

### E. Manga Details Inspector (`src/ui/details.rs`, `src/app/views/details.rs`)
- **Defects:**
  - `AUDIT-008` (High): Completely unreachable from `AllManga`, Hero card, or `book_menu` (only reachable from the 3-book Up Next queue).
  - `AUDIT-052` (Medium): `details_tab_index`, `details_synopsis_expanded`, and `details_scroll` persist across navigating to a different book; `DescriptionList` hardcodes `.columns(4)` even at `480px`.
  - `AUDIT-082` (Low): Removing the inspected book resets view to `AllManga` instead of `navigate_back`.

### F. Settings Modal (`src/ui/settings_view.rs`, `src/app/views/settings.rs`, `src/main.rs`)
- **Defects:**
  - `AUDIT-010` (High): Focus pinned to `Yomu`, breaking `Tab`; clicking inside `SettingsModal` moves focus to `dialog-layer` so `1`–`6`/`j`/`k`/`q` shortcuts stop working.
  - `AUDIT-047` (Medium): `settings.continuous` duplicated in `General` (`"Default Reading Layout"`) and `Reader` (`"Continuous Vertical Reading"`).
  - `AUDIT-049` (Medium): `app_shortcuts` omits library navigation/selection keys and misstates RTL arrow behavior.
  - `AUDIT-051` (Medium): Switching tabs does not reset `settings_scroll`; dialog width `.w(px(840.))` lacks `.max_w_full()`.
  - `AUDIT-077` (Low): Opens on `Appearance` instead of `General` (`SettingsTab::default()`).

### G. Overlays, Dialogs & Context Menus (`src/ui/overlays.rs`, `src/app/actions.rs`)
- **Defects:**
  - `AUDIT-007` (High): `series-cancel`, `properties-close`, and `help-close` call `window.close_dialog(cx)` without clearing `Yomu.overlay`, soft-locking keyboard, scroll, pinch, and modal opening.
  - `AUDIT-010` (High): `Overlay::Confirm` auto-confirms destructive actions (`ClearAllData`, `ResetSettings`, `RemoveBooks`) on `Enter`.
  - `AUDIT-043` (Medium): `Help` dialog (`?`) lacks `.max_h(...)` and scrolling, clipping at `480×360`.

### H. Reader Canvas, Header & HUD (`src/ui/reader.rs`, `src/app/reader_controller.rs`)
- **Defects:**
  - `AUDIT-045` (Medium): `reader_header` overflows at `480px`, lacks Help/Continuous/Webcomics controls, keeps `IconName::Maximize` when fullscreen, occludes HUD pill (`top_4()` behind `52px` header), and `reader_error` lacks a `"Back to Library"` button.
  - `AUDIT-053` (Medium): `reader_header` lacks CSD close button when `is_client_decorated` is true.
  - `AUDIT-081` (Low): `apply_continuous_webcomics_change` shows `"Single Page"` HUD even when `PageLayout::Double` is active.

### I. Theming & Contrast (`src/ui/theme.rs`, `src/ui/builtin_themes.toml`, `src/app/theme_controller.rs`)
- **Defects:**
  - `AUDIT-079` (Low): `System` mode hardcodes `system_dark = true` at startup, causing a dark-to-light flash on light desktops.
  - `AUDIT-080` (Low): `Gruvbox Light` `muted.foreground` (`#7c6f64`) on `#ebdbb2` falls to ~3.6:1 contrast (< 4.5:1 WCAG AA).
  - `AUDIT-073` (Low): `themes.toml` parse errors only `eprintln!` without UI toast feedback.
