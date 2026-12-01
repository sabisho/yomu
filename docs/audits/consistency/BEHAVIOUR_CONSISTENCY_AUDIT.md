# Yomu — Behaviour Consistency Audit

**Audit Date:** 2026-11-30  
**Scope:** Equivalent user interactions and runtime behaviours across all screens and controllers.

---

## 1. Scrolling Audit (Major Priority)

### Inventory of Scrollable Surfaces

| Surface | Location | Container / Handle | Scrollbar | Wheel Handling | Momentum / Bounce |
|---|---|---|---|---|---|
| **Library Grid / List** | `src/app/views/library.rs:708-731` | `v_virtual_list` + `ScrollBounce` + `VirtualListScrollHandle` (`library_scroll`) | `.vertical_scrollbar(scroll_handle)` | `.scroll_wheel(false)` → `shell.rs` `on_scroll` → `library_scroll_controller` | `ScrollBounce::enabled(true)` + `PlatformScrollController` |
| **Open Group Grid / List** | `src/app/views/library.rs:558-731` | `v_virtual_list` + `ScrollBounce` + `VirtualListScrollHandle` (`group_scroll`) | `.vertical_scrollbar(scroll_handle)` | `.scroll_wheel(false)` → `shell.rs` `on_scroll` → `library_scroll_controller` | `ScrollBounce::enabled(true)` + `PlatformScrollController` |
| **Continue Reading** | `src/ui/continue_reading.rs:74-80` | `div().overflow_y_scrollbar()` + `ScrollHandle` (`continue_reading_scroll`) | Built into `overflow_y_scrollbar()` | `.scroll_wheel(false)` → `shell.rs` `on_scroll` → `library_scroll_controller` | `.scroll_bounce(true)` + `PlatformScrollController` |
| **Manga Details** | `src/ui/details.rs:86-92` | `div().overflow_y_scrollbar()` + `ScrollHandle` (`details_scroll`) | Built into `overflow_y_scrollbar()` | `.scroll_wheel(false)` → `shell.rs` `on_scroll` → `library_scroll_controller` | `.scroll_bounce(true)` + `PlatformScrollController` |
| **Settings Content** | `src/ui/settings_view.rs:127-135` | `div().overflow_y_scrollbar()` + `ScrollHandle` (`settings_scroll`) | Built into `overflow_y_scrollbar()` | `.scroll_wheel(false)` when in `MainView::Settings`; **modal `Overlay::Settings` is outside `main-view-content`!** | `.scroll_bounce(true)` |
| **Sidebar Collections** | `src/app/views/shell.rs:120-135` | `v_virtual_list` + `ScrollBounce` + `VirtualListScrollHandle` (`collections_scroll`) | `.vertical_scrollbar(collections_scroll)` | **Does NOT set `.scroll_wheel(false)`**; uses `ScrollBounce` internal wheel handler | `ScrollBounce::enabled(true)`; **NO `PlatformScrollController` inertia** |
| **Popup Menus** | `src/ui/settings_view.rs:259` | `PopupMenu::scrollable(true)` | GPUI Kit internal | GPUI Kit internal | GPUI Kit internal |
| **Continuous Reader** | `src/ui/reader.rs:1029-1048`, `src/app/reader_controller.rs:815-1096` | Custom virtualized canvas + `ReaderScrollHandle` | `.vertical_scrollbar(handle)` | Custom `on_wheel` (zoom, horizontal pan, page-turn boundaries, continuous scroll) | `Reader::kinetic` (`KineticScroll`) |

### Confirmed Scrolling Findings

#### `BEH-01` (High) — Settings Modal & Sidebar Collections Have Broken/Divergent Wheel & Momentum Behaviour
- **Locations:**
  - `src/ui/settings_view.rs:132-135`
  - `src/app/views/shell.rs:126-132`, `src/app/views/shell.rs:447-522`
  - `src/main.rs:300-332` (`show_settings_dialog_on_window`)
- **Details:**
  1. `render_settings_view` sets `.scroll_wheel(false)` on `settings-content-scroll`, assuming `shell.rs`'s `main-view-content` `on_scroll` listener will drive `library_scroll_controller`. However, Settings is normally opened as a modal dialog (`open_settings_window` → `window.open_dialog(...)` → `SettingsModal` in `src/main.rs:74-80`), which renders inside `Root`'s dialog layer **outside** `main-view-content`! On Linux/Windows, setting `.scroll_wheel(false)` disables `ScrollBounce`'s built-in wheel handling, while `main-view-content` never receives wheel events from the modal dialog. (Confirmed by code inspection; runtime wheel responsiveness inside modal Settings requires runtime verification.)
  2. `sidebar-collections-bounce` (`src/app/views/shell.rs:126-132`) does **not** set `.scroll_wheel(false)` and is outside `main-view-content`, so it uses `ScrollBounce`'s default wheel handler without `PlatformScrollController` momentum on Linux/Windows.
- **Canonical Solution:**
  - Keep `Reader` scrolling (`ReaderScrollHandle` + `Reader::kinetic`) separate as specialized reader navigation.
  - For normal UI scrollables: either attach `PlatformScrollController` consistently to `SettingsModal` and `collections_scroll` (or allow `ScrollBounce::scroll_wheel(true)` where `PlatformScrollController` is not attached, e.g., inside `SettingsModal` and `collections_scroll`).

#### `BEH-02` (Medium) — Single `library_scroll_controller` Shared Across 5 Main-Pane Views
- **Locations:** `src/app/state.rs:199, 749-760`, `src/main.rs:845-853`, `src/app/views/shell.rs:507-520`
- **Details:** `Yomu::library_scroll_controller` is a single `PlatformScrollController` that steps `self.current_scroll_handle()` in `Yomu::render`. `apply_destination` and `navigate_to(MainView::Settings)` call `reset()`, preventing momentum from leaking across views, but `Yomu::render` (line 847) calls `self.library_scroll_controller.check_stillness_timeout(now)` unconditionally on every render frame when `reader.is_none()`, even when the controller is idle.

---

## 2. Other Repeated Interactions

### `BEH-03` (Medium) — Inconsistent Keyboard Shortcut Scopes & Labels Across Reader, Help Overlay, and Settings
- **Locations:**
  - `src/app/keybindings.rs:247-343` (non-Vim reader keys) vs `src/vim.rs` (Vim keys)
  - `src/ui/overlays.rs:114-150` (`HELP`)
  - `src/ui/settings_view.rs:662-755` (`render_tab_shortcuts`)
  - `src/ui/reader.rs:336-369, 512, 529-538` (tooltips)
- **Inconsistencies:**
  1. `reader_header` (`src/ui/reader.rs:337-358`) and `lateral_turners` (`src/ui/reader.rs:529-538`) unconditionally display `"Next page (Left or J)"` / `"Previous page (Right or K)"` in tooltips, even when `vim_mode` is `false` (where `J`/`K` do nothing).
  2. `reader-fullscreen-toggle` (`src/ui/reader.rs:512`) says `"Toggle fullscreen (F11)"`, omitting `F`.
  3. `HELP` in `overlays.rs` lists Vim-centric keys (`j, k, h, l`, `J, K`, `gg / G`, `m[a]`, `zt / zz / zb`) even when Vim mode is disabled, and omits `F11`, `?`, `Esc / q`.
  4. `render_tab_shortcuts` in `settings_view.rs` omits `h`/`l`, `Ctrl+D`/`Ctrl+U`, `zt`/`zz`/`zb`, `i` (Toggle Info), `?` (Help), `Ctrl+B` (Toggle Sidebar), and `Ctrl+Q` (Quit).

### `BEH-04` (Medium) — Button Sizing & Variant Conventions Diverge Between Views
- **Locations:**
  - `src/ui/components.rs:79-96` (`toolbar_icon_button` → `28x28px`, clamped radius)
  - `src/ui/reader.rs:309-370, 508-515` (omits explicit `.with_size` on `.child(...)` buttons, relies on `ToolbarGroup`)
  - `src/ui/sidebar.rs:266-269` (`collections-sort-btn` → `22x22px`, hardcoded `px(4.)` radius)
  - `src/ui/continue_reading.rs:220-230` & `src/ui/details.rs:228-242` (primary CTAs use default size + `ButtonRounded::Medium`) vs `src/ui/components.rs:134-156` (empty state CTAs use `CONTROL_HEIGHT_PRIMARY` + `button_radius(...)`)
  - `src/ui/settings_view.rs:776-819` (Advanced tab buttons use `.secondary().outline().small()` or `.danger().outline().small()` with hardcoded `px(6.)` radius)

### `BEH-05` (Medium) — Dialog & Overlay Escape/Enter/Focus Behaviour Differs Between Native Dialogs and `help_overlay`
- **Locations:**
  - `src/app/actions.rs:206-260, 526-565, 590-630`
  - `src/main.rs:308-331`
  - `src/app/keybindings.rs:17-70, 195-207, 222-231`
  - `src/ui/overlays.rs:152-250`
- **Inconsistencies:**
  - `Confirm`, `Properties`, `Series`, and `Settings` use `window.open_dialog` / `window.open_alert_dialog` and are tracked in `Yomu::overlay`.
  - `Confirm` accepts `"enter" | "y"` and cancels on `"escape" | "n" | "q"`. `Properties` closes on `"escape" | "enter" | "space" | "q"`. `Settings` closes on `"escape" | "q" | "C-,"`. `Series` only intercepts `"escape"` in `on_key` and relies on `InputEvent::PressEnter` to save.
  - `help_overlay` is a custom `div().occlude()` scrim inside `render_reader` (not a GPUI `Dialog`), closing on `"escape" | "?" | "q"`. Clicking the backdrop of `help_overlay` stops propagation (`on_click(|_, _, cx| cx.stop_propagation())`) instead of dismissing, whereas GPUI Kit `Dialog` supports configurable backdrop-click dismissal.

### `BEH-06` (Low) — Inconsistent Dropdown Menu Anchor & Sizing
- **Locations:**
  - `src/ui/sidebar.rs:274` (`collections-sort-btn`: `Anchor::BottomLeft`, `min_w(px(170.))`)
  - `src/ui/sidebar.rs:332` (`sidebar-import-btn`: `Anchor::BottomLeft`, `min_w(px(180.))`)
  - `src/ui/toolbar.rs:310` (`toolbar-sort`: `Anchor::TopRight`, `min_w(px(200.))`)
  - `src/ui/reader.rs:389, 476` (`reader-layout-toggle`: `Anchor::TopRight`, `min_w(px(180.))`; `reader-fit-toggle`: `Anchor::TopRight`, `min_w(px(140.))`)
  - `src/ui/settings_view.rs:254` (`macos_dropdown_button`: `Anchor::TopRight`, `min_w(px(160.))`, `max_h(px(280.)).scrollable(true)`)
  - `src/ui/continue_reading.rs:247` & `src/ui/details.rs:255` (`Anchor::TopRight`, `min_w(px(200.))` from `append_book_menu_entries`)
- **Note:** Most dropdowns are consistent; only `settings_view.rs` enables `.scrollable(true)` (needed for the long color scheme list).

### `BEH-07` (Low) — Context Menu & Group Click Selection Clearing Behaviour
- **Locations:** `src/app/actions.rs:48-51, 83-86`, `src/app/views/library.rs:35-44, 71-81`
- **Details:** Right-clicking an unselected book clears `self.selection` (`actions.rs:48-51`), and right-clicking a group whose members are not in `self.selection` clears `self.selection` (`actions.rs:83-86`). Clicking a book while `selection` is non-empty toggles selection (`select_click`), whereas clicking a group while `selection` is non-empty toggles the entire group (`toggle_group_selection`). Consistent within `library.rs`, though `continue_reading.rs` hero "More options" menu also runs `build_book_context_menu` and can clear library selection as a side effect.

### `BEH-08` (Low) — `PopupMenuItem` Danger Styling Lost in `append_book_menu_entries`
- **Locations:** `src/menu.rs:38, 112-117` vs `src/app/actions.rs:124-132`
- **Details:** `menu::Item` computes `danger: true` for destructive actions (`Remove`, `RemoveSelected`), but `append_book_menu_entries` never reads `item.danger` when constructing `PopupMenuItem`.
