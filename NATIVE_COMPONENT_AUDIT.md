# Yomu — Comprehensive GPUI Kit 0.11.0 Native Component Adoption Audit

**Target Toolkit:** `gpui-kit = "0.11.0"` (`vendor/gpui-component`, `gpui-fast = "0.1.19"`)  
**Scope:** Full UI presentation layer (`src/ui/`), view adapters (`src/app/views/`), orchestration overlays/menus (`src/app/actions.rs`, `src/main.rs`), and theming (`src/ui/theme.rs`).  
**Baseline:** Read-only architectural audit; no source files modified.

---

## 1. Executive Summary

Yomu's UI presentation layer has already undergone substantial native GPUI Kit 0.11.0 adoption:
- **Shell & Navigation:** Uses `Sidebar`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem`, `Toolbar`, `ToolbarGroup`, and `StatusBar`.
- **Library & Collections:** Uses `v_virtual_list`, `ScrollBounce`, `Scrollbar`, `ListItem` (for list rows), `Checkbox`, `Skeleton`, `Progress`, `Tag`, `Label`, and `Empty`.
- **Details & Settings:** Uses `TabBar`/`Tab`, `Collapsible`, `DescriptionList`, `GroupBox`, `Separator`, `Switch`, `Table`, `Link`, and `Button::dropdown_menu_with_anchor`.
- **Overlays & Feedback:** Uses `Root`, `window.open_dialog`, `window.open_alert_dialog`, `window.push_notification(Notification::info(...))`, `ContextMenuExt`, `PopupMenu`, `Alert::error`, `Spinner`, and `EffectTransition`.

However, this audit identified **14 concrete adoption, semantic, accessibility, and consolidation opportunities** where Yomu either:
1. Uses a native component with a suboptimal slot or wrapper (e.g. `StatusBar::child` instead of `StatusBar::left`; `ToolbarGroup::content` wrapping `Button` in `div()` instead of `ToolbarGroup::child`; `Sidebar` footer using raw `Button` + `h_flex()` instead of `SidebarMenuItem`).
2. Manually constructs a floating modal/scrim (`help_overlay` in `src/ui/overlays.rs`) instead of `Dialog` + `Table`, and duplicates shortcut data with `src/ui/settings_view.rs`.
3. Lacks accessibility labels/roles on interactive `Toggle` controls (`src/ui/toolbar.rs`) and `library_poster_tile` cards (`src/ui/library_view.rs`).
4. Duplicates empty-state rendering across `src/ui/continue_reading.rs` and `src/app/views/library.rs`.
5. Maintains custom `settings_view.rs` scaffolding where `gpui_kit::component::setting::Settings` now exists as a `RenderOnce` component in 0.11.0 (with documented state-ownership trade-offs).

---

## 2. Complete UI Element Inventory & Component-to-Role Mapping

### Classification Legend
- **A — Direct Native Replacement:** An official GPUI Kit 0.11.0 component directly supports the required functionality.
- **B — Native Composition:** Multiple official GPUI Kit 0.11.0 components can be composed cleanly.
- **C — GPUI Primitive Is Best:** GPUI primitives (`div`, `img`, `h_flex`, `v_flex`) are the right tool; no higher-level component fits.
- **D — Custom Implementation Justified:** Domain-specific behavior or verified GPUI Kit 0.11.0 gap requires custom code.
- **E — Existing Implementation Already Correct:** Already uses the best available native GPUI Kit 0.11.0 component.
- **F — Potentially Unnecessary Implementation:** Redundant/duplicate helper or dead test-only code that can be consolidated or removed.

### 2.1 Application Shell, Navigation & Toolbar

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Two-pane shell layout (`render_two_pane_shell`) | `src/app/views/shell.rs:15-427` | Orchestrates sidebar, toolbar, content router, swipe-back, status bar, `image_cache` | Retain orchestration with `div()` + `EffectTransition` | `gpui_kit::image_cache`, `EffectTransition` | **E** | None (application shell). | — |
| Main navigation sidebar (`render_sidebar`) | `src/ui/sidebar.rs:44-246` | Persistent 240px collapsible left nav | `Sidebar`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem` | `gpui_kit::component::sidebar::*` | **E** | Keep `Sidebar` + `SidebarMenu`. | — |
| Sidebar brand header | `src/ui/sidebar.rs:62-106` | Non-interactive "YOMU" brand header with macOS traffic-light clearance (`pl(px(80.))`) | `h_flex()` + `Icon` + `Label` | `SidebarHeader` is interactive/hover-accented (`sidebar/header.rs:93-100`), unsuitable for static brand | **C** | Optional: replace raw `div().text_sm()` / `div().text_xs()` with `Label`. | Low |
| Sidebar footer `Settings` button (`sidebar-settings-btn`) | `src/ui/sidebar.rs:205-232` | Opens Settings dialog; manually builds `h_flex().child(Icon).child(div("Settings"))` inside `Button` | `SidebarMenu` + `SidebarMenuItem::new("Settings")` | `SidebarMenuItem` (`sidebar/menu.rs:95`) handles icon, left-alignment, and `collapsed` state natively | **A** | Replace manual `Button` + `h_flex` with `SidebarMenu` + `SidebarMenuItem` (keep `Import` as `Button::dropdown_menu_with_anchor` since `SidebarMenuItem` lacks dropdown trigger). | Medium |
| Main toolbar (`render_main_toolbar`) | `src/ui/toolbar.rs:50-376` | Top 52px bar with nav, search, selection actions, view/sort toggles, CSD close | `Toolbar`, `ToolbarGroup` | `gpui_kit::component::toolbar::{Toolbar, ToolbarGroup}` | **A** (Partial) | Use `ToolbarGroup::child(...)` instead of `.content(div().debug_selector(...).child(Button))` so `ToolbarGroup` applies `prepare_for_toolbar()` and roving focus sizing; add `.accessibility_label(...)` to `Toggle`s. | High |
| Search input container | `src/ui/toolbar.rs:118-145` | Centered search field with `⌘K`/`Ctrl+K` `Kbd` suffix | `Input::new(input)` + `Kbd` | `Input` (`input/mod.rs`), `Kbd` (`kbd.rs:33`) | **E** | Outer `div` provides translucent `with_alpha(colors.surface, 0.6)` styling; `Input` + `Kbd` are native. | — |
| Selection action bar | `src/ui/toolbar.rs:160-238` | In-place bulk selection count + Select All / Remove / Cancel | `ToolbarGroup` + `Button` | `ToolbarGroup`, `Button` | **E** | Use `ToolbarGroup::child(...)` directly on `Button`s. | Low |
| View/Grouping toggles (`grouping-mode-toggle`, `view-mode-toggle`) | `src/ui/toolbar.rs:242-290` | Toggle series grouping and Grid/List mode | `Toggle` (with `.accessibility_label`) | `gpui_kit::component::button::Toggle` | **A** (A11y) | Add `.accessibility_label(tooltip)` to both `Toggle` controls. | High |
| Sort dropdown (`toolbar-sort`) | `src/ui/toolbar.rs:292-359` | Sort field & direction menu | `Button::dropdown_menu_with_anchor` + `PopupMenuItem` | `DropdownMenu`, `PopupMenuItem` | **E** | None. | — |
| Open-group navigation indicator | `src/ui/toolbar.rs:97-107`, `src/app/views/shell.rs:88-109` | Only shows `<` back button when inside a series/folder group | `Breadcrumb` + `BreadcrumbItem` | `gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem}` | **A** | Add `Breadcrumb` (`All Manga > <Group Name>`) when `open_group.is_some()` for clear hierarchical orientation. | Medium |
| Bottom status bar | `src/app/views/shell.rs:244-269` | Displays active view title and item/selection count | `StatusBar::new().left(...).right(...)` | `gpui_kit::component::status_bar::StatusBar` (`status_bar.rs:52-61`) | **A** | Move `view_title` from `.child(...)` (center slot) to `.left(...)` (start-pinned slot). | Low |

### 2.2 Library & Continue Reading

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Virtualized library grid & list | `src/app/views/library.rs:628-795` | $O(1)$ viewport-culled grid/list of books & folders | `v_virtual_list`, `ScrollBounce`, `Scrollbar::vertical` | `gpui_kit::component::v_virtual_list`, `ScrollBounce`, `Scrollbar` | **E** | None; preserves virtualization & pinch scaling. | — |
| Book & Folder Grid Poster Tiles (`render_book_card`, `render_folder_card`) | `src/ui/library_view.rs:471-622`, `777-920` | Borderless portrait poster cards with cover `img`, `Skeleton`, `Tag`, `Checkbox`, `Label`, `Progress` | `library_poster_tile` (`div().id(...)`) + native `Skeleton`, `Tag`, `Checkbox`, `Label`, `Progress` | No native media poster card in 0.11.0 | **D** / **B** | Keep borderless poster tile baseline; add `.accessibility_label(title)` (and `Role::ListItem` or `Role::Button`) to `library_poster_tile`. | High |
| Book & Folder List Rows (`render_book_list_row`, `render_folder_list_row`) | `src/ui/library_view.rs:625-774`, `923-1046` | Compact horizontal list rows | `ListItem` + `Checkbox` + `Skeleton` + `Tag` + `Progress` + `Label` | `gpui_kit::component::list::ListItem` | **E** | Already migrated to native `ListItem` with `.accessibility_label()`. | — |
| Responsive grid math (`compute_responsive_grid_scaled`) | `src/ui/components.rs:146-200` | Auto-fill column & aspect-ratio card sizing + pinch zoom | Custom pure layout math | `grid_layout` is fixed-column; no auto-fill minmax grid in 0.11.0 | **D** | Retain. | — |
| Empty library / search states | `src/ui/continue_reading.rs:62-115`, `src/app/views/library.rs:297-387` | Zero-state prompt with Import Files / Import Folder CTAs | `Empty`, `EmptyHeader`, `EmptyMedia`, `EmptyTitle`, `EmptyDescription`, `EmptyContent` | `gpui_kit::component::empty::*` | **F** (Duplicate) | Consolidate duplicated `Empty` library prompt into one shared helper in `src/ui/components.rs`. | Medium |
| Continue Reading Hero Card | `src/ui/continue_reading.rs:152-310` | Featured in-progress book banner with cover, `Progress`, `genre_tag`, `Button`, `dropdown_menu_with_anchor` | Custom `div()` card composing native `Progress`, `Tag`, `Button` | No native hero media card in 0.11.0 | **B** | Replace raw `div().text_*` titles/subtitles with `Label`. | Low |
| Continue Reading Up Next Queue | `src/ui/continue_reading.rs:312-402` | Compact 3-item vertical queue | `ListItem` + `img` | `ListItem` (`list/list_item.rs`) | **E** | Add `.accessibility_label(item.display_title)` on `ListItem`. | Medium |

### 2.3 Details & Information Views

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Manga Details screen (`render_manga_details`) | `src/ui/details.rs:39-403` | Cover, `Skeleton`, `Tag`, `Collapsible` synopsis, `Button`, `TabBar`/`Tab`, `DescriptionList`, `Progress` | Native composition | All sub-widgets are native 0.11.0 | **E** | Replace raw `div().text_*` title/subtitle/progress labels with `Label` for typography consistency. | Low |
| Missing book empty state | `src/app/views/details.rs:21-48` | Fallback when `book_id` not found | `Empty` + `Button` | `gpui_kit::component::empty::Empty` | **E** | None. | — |

### 2.4 Reader & Reader Overlays

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Reader page canvas & dual-spread geometry | `src/ui/reader.rs:609-1039` | Single/double spread rendering, RTL reversal, continuous vertical layout, 1:1 drag/pinch | Custom `div()` + `img()` (`page_layer`) + `Spinner` + `Alert::error` | Domain-specific manga viewer | **D** | Retain domain engine. | — |
| Reader continuous scrollbar (`ReaderScrollHandle`) | `src/ui/reader.rs:116-144` | Syncs continuous reader offset with native `Scrollbar` | `ScrollableElement::vertical_scrollbar` | `ScrollbarHandle` trait | **E** | None. | — |
| Autohiding `reader_header` | `src/ui/reader.rs:243-508` | Hover-revealed top bar with Back, `Label`, Prev/Next, `Tag` page counter, Layout/Fit dropdowns, Fullscreen | `Toolbar` + `ToolbarGroup` inside hover-reveal `div()` | `Toolbar`, `ToolbarGroup`, `Button`, `Label`, `Tag`, `PopupMenuItem` | **B** | Wrap the three header sections in `Toolbar` / `ToolbarGroup` for consistent toolbar sizing and roving keyboard focus. | Medium |
| Lateral turn chevrons (`lateral_turners`) | `src/ui/reader.rs:511-591` | Edge hover zones revealing Prev/Next `Button`s | Hover `div()` + native `Button` + `Icon` | No native proximity-hover overlay in 0.11.0 | **D** / **B** | Retain. | — |
| Reader HUD / Info / Vim pills (`pill`) | `src/ui/reader.rs:910-952`, `src/ui/components.rs:257-261` | Centered floating status pill | `Tag::secondary()` | `Tag` (`tag.rs`) | **E** / **F** | `pill()` is a tiny wrapper; fine as-is or inline `h_flex().justify_center().child(Tag::secondary()...)`. | Low |
| Keyboard Help Overlay (`help_overlay`) | `src/ui/overlays.rs:151-233` | In-reader `?` shortcut cheat-sheet modal with manual scrim & `EffectTransition` | `Dialog` (or `Sheet`) + `Table` (`TableHeader`, `TableBody`, `TableRow`, `TableCell`) | `Dialog`, `Table` | **A** / **B** | Replace manual scrim/panel `div()` with `window.open_dialog` (or `Dialog` + `Table` reusing `settings_view`'s shortcut table styling), ensuring focus returns to reader canvas on close. | High |

### 2.5 Settings View

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Split-pane Settings (`render_settings_view`) | `src/ui/settings_view.rs:46-986` | 6-tab preferences UI using `Sidebar`, `SidebarMenu`, `SidebarMenuItem`, `GroupBox`, `Separator`, `Switch`, `Table`, `Link`, `Tag`, `Label`, `Button::dropdown_menu_with_anchor` | `gpui_kit::component::setting::Settings` (or retain current composition) | `setting::{Settings, SettingPage, SettingGroup, SettingItem, SettingField}` exists as `RenderOnce` in 0.11.0 | **B** (Retain with note) / **A** (Optional) | See Gap Analysis §2: `Settings` owns internal `SettingsState` (breaking `Yomu.settings_tab` & pure-props) and `DropdownField` requires `SharedString` round-tripping. Current composition already uses native `Sidebar`, `GroupBox`, `Switch`, `Separator`, `Table`, `Link`. | Low (Defer) |
| `macos_dropdown_button` helper | `src/ui/settings_view.rs:242-272` | Enum dropdown selector using `Button::dropdown_menu_with_anchor` + `PopupMenuItem` | `Button::dropdown_menu_with_anchor` (or `Select` if searchable) | `Select` requires `Entity<SelectState<D>>` per dropdown; `Button::dropdown_menu_with_anchor` is the documented stateless pattern | **E** | None (appropriate for stateless enum pickers). | — |

### 2.6 Dialogs, Overlays & Shared Helpers

| Existing Implementation | Current Location | Actual Purpose | Best Native Replacement | API Availability | Category | Required Changes | Priority |
|---|---|---|---|---|---|---|---|
| Confirmation alerts (`open_confirm_alert`) | `src/app/actions.rs:568-662` | Destructive action confirmations | `window.open_alert_dialog` (`AlertDialog`) | `WindowExt::open_alert_dialog` | **E** | None. | — |
| Set Series dialog (`open_series_dialog`) | `src/app/actions.rs:139-261` | Edit series name for 1 or N books | `window.open_dialog` + `Input` + `Button` | `WindowExt::open_dialog`, `Input` | **E** | None. | — |
| Properties dialog (`open_properties_dialog`) | `src/app/actions.rs:501-566` | Book metadata inspector | `window.open_dialog` + `DescriptionList` | `WindowExt::open_dialog`, `DescriptionList` | **E** | None. | — |
| Context menus (`build_book_context_menu`, `build_group_context_menu`) | `src/app/actions.rs:25-137` | Right-click book/group menus | `ContextMenuExt::context_menu` + `PopupMenuItem` | `gpui_kit::component::menu::*` | **E** | None. | — |
| Toast notifications (`show_toast`) | `src/main.rs:186-212` | Transient info feedback | `window.push_notification(Notification::info(...))` | `WindowExt::push_notification` | **E** | None. | — |
| `stat_badge`, `stat_badge_label`, `genre_tag` | `src/ui/components.rs:264-294` | Inline count & genre pills | `Tag::primary().small()` / `Tag::secondary().small()` | `Tag` (`Badge` in 0.11.0 is an absolute-positioned corner overlay, not an inline pill) | **E** | None (`Tag` is semantically correct for inline pills; `Badge` is for corner-overlay counts). | — |
| `toolbar_icon_button` | `src/ui/components.rs:81-98` | Standardized 28x28 ghost icon `Button` with tooltip & a11y label | `Button` | `gpui_kit::component::button::Button` | **E** | None. | — |
| `segmented_button`, `inner_radius`, `search_shortcut_str` | `src/ui/components.rs:69-73, 101-121, 210-217` | `#[cfg(test)]`-only helpers | Remove or move into `#[cfg(test)] mod tests` | N/A | **F** | Move test-only helpers inside `#[cfg(test)] mod tests` to keep production module clean. | Low |
| `PlatformScrollController` | `src/ui/scroll.rs:53-306` | Kinetic trackpad inertia on Linux/Windows | GPUI native `ScrollHandle` when upstream supports Linux/Windows inertia | Upstream GPUI lacks Linux/Windows momentum | **D** | Retain until upstream GPUI adds Linux/Windows trackpad inertia. | — |

---

## 3. Deep Behavioral, Accessibility, Performance & Theming Audit

### 3.1 Interaction & Accessibility
- **Missing Accessibility Labels on `Toggle`s:** `grouping-mode-toggle` (`src/ui/toolbar.rs:254`) and `view-mode-toggle` (`src/ui/toolbar.rs:280`) set `.tooltip(...)` but omit `.accessibility_label(...)`.
- **Missing Accessibility Labels on Grid Poster Tiles:** `library_poster_tile` (`src/ui/library_view.rs:62-71`) renders clickable cards without `.accessibility_label(...)`, whereas `ListItem` rows (`render_book_list_row`, `render_folder_list_row`) properly set `.accessibility_label(...)`.
- **Continue Reading Queue Items:** `ListItem` in `src/ui/continue_reading.rs:330` omits `.accessibility_label(...)`.
- **Toolbar Roving Focus:** Wrapping `ToolbarGroup` items in `div().debug_selector(...).child(Button...)` via `.content(...)` (`src/ui/toolbar.rs:174-237, 250-359`) bypasses `ToolbarGroup::child()`, which normally calls `prepare_for_toolbar()` and propagates `Size`.
- **Keyboard Help Overlay Focus:** `help_overlay` (`src/ui/overlays.rs:151-233`) does not use `FocusTrapElement` or `Dialog`; it relies on `Yomu::on_key` intercepting `?` / `Esc` and a manual `occlude()` scrim.

### 3.2 Layout & Responsiveness
- **Virtualization Preserved:** `v_virtual_list` with `LibraryRowCache` (`src/app/views/library.rs:443-795`) avoids per-frame allocations and handles dynamic viewport widths cleanly.
- **Open Group Hierarchy:** Entering a series/folder group only shows a `<` icon button in the toolbar (`group-back`); adding a `Breadcrumb` makes the current location explicit.
- **Status Bar Alignment:** `StatusBar` in `src/app/views/shell.rs:250` places `view_title` in `.child(...)` (center) instead of `.left(...)`.

### 3.3 Performance
- **Zero UI-Thread Sync I/O:** Verified `settings_view.rs` uses async cached `cover_size`, `pagecache` caches memory budget via `OnceLock`, and `BoundedCoverCache` caps textures at 256 entries.
- **Zero Per-Frame Entity Creation:** All `InputState` and `ScrollHandle` instances live on `Yomu` (`src/app/state.rs`).

### 3.4 Theming
- **Consistent `UiColors` + `KitTheme`:** All colors flow from `UiColors::from_app(cx)` (`src/ui/theme.rs:48-57`) and `builtin_themes.toml` / `themes.toml`. Zero hardcoded hex colors exist in `src/ui/` or `src/app/` rendering code.
- **Typography Consistency:** Some headings/subtitles in `continue_reading.rs`, `details.rs`, and `sidebar.rs` use raw `div().text_sm().text_color(...)` instead of `Label::new(...)`.
