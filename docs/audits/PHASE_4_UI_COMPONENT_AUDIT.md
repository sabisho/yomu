# Phase 4 — UI Component Audit (GPUI Kit 0.11.0)

**Date:** 2026-11-25  
**Scope:** Read-only audit of `src/ui/`, `src/app/views/`, and `src/main.rs` against installed **GPUI Kit 0.11.0** (`gpui-fast 0.1.19`, `vendor/gpui-component` 0.11.0).

---

## 1. Components Already Using Native GPUI Kit 0.11.0 APIs Correctly

- **Buttons & Button Groups:** `Button`, `ButtonGroup` (`src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/reader.rs`, `src/ui/details.rs`, `src/ui/continue_reading.rs`, `src/ui/settings_view.rs`, `src/app/actions.rs`).
- **Sidebar & Navigation:** `Sidebar`, `SidebarCollapsible::Offcanvas`, `SidebarGroup`, `SidebarMenu`, `SidebarMenuItem` (`src/ui/sidebar.rs`, `src/ui/settings_view.rs`).
- **Menus & Dropdowns:** `DropdownMenu`, `PopupMenu`, `PopupMenuItem` (`src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/settings_view.rs`, `src/app/actions.rs`, `src/ui/reader.rs`).
- **Inputs & Text:** `Input`, `InputState` (`src/ui/toolbar.rs`, `src/app/actions.rs`), `Label` across views.
- **Tabs, Tables & Group Boxes:** `TabBar`/`Tab` (`src/ui/details.rs`), `Table` (`src/ui/settings_view.rs`), `GroupBox` & `Separator` (`src/ui/settings_view.rs`).
- **Dialogs & Notifications:** `window.open_dialog`, `window.close_dialog`, `window.has_active_dialog`, `window.push_notification`, `AlertDialog` (`src/main.rs`, `src/app/actions.rs`, `src/app/keybindings.rs`).
- **Metadata & Tags:** `DescriptionList` (`src/app/actions.rs` properties dialog), `Tag` (`src/ui/components.rs`, `src/ui/library_view.rs`, `src/ui/overlays.rs`, `src/ui/settings_view.rs`), `Kbd` (`src/ui/toolbar.rs` search suffix).
- **Virtualization & Scrolling:** `v_virtual_list`, `VirtualListScrollHandle`, `ScrollableElement`, `ScrollBounce`, `Scrollbar` (`src/app/views/library.rs`, `src/ui/reader.rs`).
- **Progress:** `Progress` (`src/ui/continue_reading.rs`, `src/ui/details.rs`, `src/ui/library_view.rs`).

---

## 2. Confirmed Inconsistencies & Bugs

1. **Duplicated Progress Bars on Book Cards (`src/ui/library_view.rs:505-516` & `556-566`):**
   - `render_book_card` renders **both** a manual `div()` progress bar overlaid on the bottom edge of the cover image *and* a native `Progress::new("card-prog-...")` bar in the footer directly underneath.
   - **Fix:** Remove the redundant manual `div()` progress bar on the cover image and keep the single native `Progress` indicator in the card footer.
2. **Misleading `Ch. x of y` / `Ch. x` Labels for Page Counts:**
   - `src/ui/library_view.rs:543`: `format!("Ch. {current} of {total}")`
   - `src/ui/library_view.rs:692`: `format!("Ch. {current} of {total} · {:.0}%", ...)`
   - `src/app/views/continue_reading.rs:183`: `format!("Ch. {current} of {total}")`
   - `src/app/views/continue_reading.rs:213`: `format!("Ch. {current}")`
   - **Fix:** Replace `Ch.` with `Page` (`Page {current} of {total}` / `Page {current}`).
3. **External URL Buttons Instead of Native `Link` (`src/ui/settings_view.rs:948-975`):**
   - `render_tab_about` uses `Button::new("about-author-link-btn")` and `Button::new("about-repo-link-btn")` with `cx.open_url(...)` instead of `gpui_kit::component::link::Link::new(id).href(...)`.
   - **Fix:** Migrate to native `Link` with `href(...)`.
4. **`Switch::on_click` Instead of `Switch::on_change` (`src/ui/settings_view.rs`):**
   - `gpui-component 0.11.0` provides `Switch::on_change(&bool, &mut Window, &mut App)`. All 7 `Switch` controls in `settings_view.rs` currently use `on_click`.
   - **Fix:** Migrate `Switch` callbacks to `on_change`.
5. **Manual Selection Checkboxes on Book & Folder Cards (`src/ui/library_view.rs:456-473`, `860-889`):**
   - Book cards and folder cards draw manual `div().size(px(20.)).rounded(px(4.)).bg(colors.accent)` squares with `IconName::Check` / `IconName::Minus`.
   - `gpui_kit::component::checkbox::Checkbox` in `0.11.0` supports `.checked(bool)`, `.indeterminate(bool)`, `.small()`, and `.tab_stop(false)`.
   - **Risk/Note:** Clicking a card already toggles selection in `on_click`; using `Checkbox` purely as a visual indicator with `.tab_stop(false)` (or ensuring clicks don't double-toggle) must be verified carefully in tests.
6. **Button Primary Color Overrides (`src/ui/continue_reading.rs:262-263`, `src/ui/details.rs:220-221`):**
   - `Button::new(...).primary()` has explicit `.bg(colors.accent).text_color(colors.accent_foreground)` overrides. Need to verify whether `cx.theme().primary` already matches `colors.accent` (via `UiColors` theme sync) or if `UiColors` intentionally maps `accent` from `colors.accent`.
7. **Legacy `div().debug_selector(...)` Wrappers (`src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/settings_view.rs`, `src/app/views/library.rs`):**
   - Several buttons are wrapped in `div().debug_selector(|| "...".into()).child(Button::new(...))` solely for `cx.debug_bounds(...)` in `src/tests.rs`. Since `Button` already calls `.test_support()` in `0.11.0`, these wrappers can be evaluated for cleanup if tests use `TestWindowExt::try_find`, or retained minimally where `src/tests.rs` relies on `debug_bounds`.

---

## 3. Components Evaluated & Intentionally Retained as Custom

| Component | Location | Why Retained (Verified Against 0.11.0) |
|---|---|---|
| Settings Modal Layout | `src/ui/settings_view.rs` | `gpui_component::setting::Settings` embeds a search bar, resizable sidebar, and `SettingField` wrappers that alter Yomu's fixed `840x520` modal, `Shortcuts` table, and `About` card. Existing view already uses native `Sidebar`, `GroupBox`, `Separator`, `Switch`, `DropdownMenu`, and `Table`. |
| Stateless Dropdowns | `src/ui/settings_view.rs` (`macos_dropdown_button`) | Uses native `Button` + `DropdownMenu` + `PopupMenuItem`. Replacing with `Select`/`SelectState` would add `Entity<SelectState>` lifecycle/focus overhead for static enum options with no search need. |
| Composite Shortcut Pills | `src/ui/overlays.rs`, `src/ui/settings_view.rs` | `gpui_component::kbd::Kbd::new` requires a single `gpui::Keystroke`. Multi-key/pattern labels (`"j, k, h, l / Arrows"`, `"{count}G"`, `"m{a-z} / '{a-z}"`) cannot be represented by `Kbd` and are cleanly rendered with native `Tag::secondary()`. |
| Inline Count Badges | `src/ui/components.rs` (`stat_badge`), `src/ui/library_view.rs` | `gpui_component::badge::Badge` wraps a target element (overlay dot/count/icon). Standalone inline counts in sidebar rows and card corners are already using native `Tag::primary().small()` / `Tag::secondary().small()`. |
| Reader Error Placeholder | `src/ui/reader.rs` (`reader_error`, `reader_page_error`) | Centered full-canvas / per-page placeholder with `TriangleAlert` + `Label`. `Alert::error` is a horizontal bordered banner card suited for inline form/page banners, not full-page centered reader canvases. |
| Window Initialization | `src/main.rs` | Existing `cx.open_window` integrates `Yomu::new` with `Root::new(view, window, cx)`, custom window options (`Decorations::Client`, `app_id`), and handle capture. `gpui_kit::open_window` offers no functional advantage here. |
| `UiColors` Theme Bridge | `src/ui/theme.rs` | Bridges custom `themes.toml` (Gruvbox, Catppuccin, etc.) and `ColorTokens` into GPUI Kit's `Theme` while providing `widget_opacity` and `surface_hover` helpers. |
| `PlatformScrollController` | `src/ui/scroll.rs` | `gpui-fast 0.1.19` still does not synthesize post-lift trackpad inertial `ScrollEvent`s on Linux/Windows. |

---

## 4. Prioritized Stage B Implementation Plan

1. **Batch 1 — Progress Indicators & Page Labels:**
   - Remove the duplicate manual `div()` progress bar on `render_book_card` cover images (`src/ui/library_view.rs`).
   - Replace `Ch. {current} of {total}` / `Ch. {current}` with `Page {current} of {total}` / `Page {current}` (`src/ui/library_view.rs`, `src/app/views/continue_reading.rs`).
2. **Batch 2 — Native `Link`, `Switch::on_change`, and `Checkbox` Evaluation:**
   - Replace external URL `Button`s in `render_tab_about` (`src/ui/settings_view.rs`) with native `gpui_kit::component::link::Link`.
   - Switch `Switch::on_click` calls in `src/ui/settings_view.rs` to `Switch::on_change`.
   - Evaluate and, if clean and non-interfering with card click handling, adopt `Checkbox::new(...).small().checked(true).indeterminate(...)` or verify native behavior in `src/ui/library_view.rs`.
3. **Batch 3 — Details `DescriptionList`, Button Variant Consistency & Cleanup:**
   - Evaluate `DescriptionList` in `src/ui/details.rs` Overview/Info metadata grids.
   - Check redundant `.bg(colors.accent).text_color(colors.accent_foreground)` overrides on `.primary()` buttons in `src/ui/continue_reading.rs` and `src/ui/details.rs`.
4. **Stage C — Final Consistency Review & Full Validation:**
   - Verify `fmt`, `check`, `clippy`, `cargo test --all-targets`, `--features x11`, release build, and write `docs/audits/PHASE_4_IMPLEMENTATION_REPORT.md` + update `docs/agent-handoff.md`.
