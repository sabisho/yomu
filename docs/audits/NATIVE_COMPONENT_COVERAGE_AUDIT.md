# Yomu — Native Component Coverage & Visual Regression Audit

**Toolkit Baseline:** `gpui-kit = "=0.11.0"` (`gpui-component = 0.11.0`, `gpui-fast = 0.1.13` / `gpui-fast-linux = 0.1.13`).

---

## 1. Complete Inventory of Custom UI Components

| Component / Helper | Location | Purpose |
| --- | --- | --- |
| `toolbar_icon_button`, `segmented_button`, `control_icon` | `src/ui/components.rs` | Standardized wrappers around native `Button` / `Icon` |
| `pill`, `stat_badge`, `genre_tag` | `src/ui/components.rs` | Semantic wrappers around native `Tag` |
| `selection_checkbox` | `src/ui/library_view.rs` | Non-tab-stop wrapper around native `Checkbox` |
| `library_grid_card`, cover format/page/series overlay badges | `src/ui/library_view.rs` | Virtualized book & series cards with translucent cover-art badges |
| `macos_dropdown_button`, `settings_card`, `settings_divider`, `settings_row` | `src/ui/settings_view.rs` | Settings layout helpers wrapping `Button::dropdown_menu_with_anchor`, `GroupBox`, `Separator` |
| `reader_header`, `lateral_turners`, `reader_loading`, `reader_error`, `reader_page_error` | `src/ui/reader.rs` | Autohiding reader header, lateral turn chevrons, loading/error states |
| `ReaderScrollHandle` | `src/ui/reader_state.rs` / `src/ui/reader.rs` | `ScrollbarHandle` adapter for continuous reader vertical scrollbar |
| `help_overlay` | `src/ui/overlays.rs` | Reader-scoped keyboard shortcuts modal (`reader.show_help`) |
| `PlatformScrollController` | `src/ui/scroll.rs` | Linux/Windows trackpad kinetic scroll fallback on `ScrollHandle` |
| Search bar translucent container | `src/ui/toolbar.rs` | Translucent surface wrapper around native `Input` |

---

## 2. Available Native GPUI Kit 0.11.0 Alternatives

- **Buttons, Menus & Popovers:** `Button`, `DropdownMenu` (`DropdownMenuPopover::on_open_change`), `PopupMenu`, `PopupMenuItem`, `ContextMenuExt`, `Popover`
- **Dialogs & Overlays:** `WindowExt::open_dialog`, `WindowExt::open_alert_dialog`, `AlertDialog`, `Dialog`
- **Inputs & Controls:** `Input` (`InputState`), `Switch`, `Checkbox`, `Select` (`SelectState`), `Kbd`
- **Layout & Feedback:** `Sidebar` (`SidebarCollapsible::Offcanvas`, `SidebarMenu`, `SidebarMenuItem`), `StatusBar`, `TabBar`/`Tab`, `DescriptionList`, `Empty`, `GroupBox`, `Separator`, `Table`, `Tag`, `Progress`, `ListItem`, `Spinner`, `ScrollableElement`, `EffectTransition`

---

## 3. Components / APIs Adopted or Replaced

- **`DropdownMenuPopover::on_open_change` (`gpui-component 0.11.0`) in `src/ui/reader.rs`:**
  - Replaced hover-only visibility tracking on `reader_header` with `DropdownMenuPopover::on_open_change` callbacks (`reader-layout-toggle` bit 0, `reader-fit-toggle` bit 1) wired to `Yomu.reader_header_menu_mask` so the native popover lifecycle keeps its trigger toolbar visible while open.
- **Native `window.focus(&self.focus_handle, cx)` restoration across `Dialog` / `AlertDialog` lifecycles (`src/main.rs`, `src/app/actions.rs`):**
  - Wired root focus restoration into `close_overlay_window`, `show_settings_dialog_on_window::on_close`, `open_series_dialog::on_close`, `open_properties_dialog::on_close`, and `show_confirm_alert_on_window::on_ok` / `on_cancel`.

---

## 4. Custom Implementations Intentionally Retained & Reasons

- **`help_overlay` (`src/ui/overlays.rs`):** Retained as a lightweight `reader.show_help`-driven overlay (with `.occlude()` and mouse/scroll `stop_propagation()`) rather than migrating to `window.open_dialog`, preserving reader-scoped state and existing test contracts.
- **Cover-art overlay badges (`src/ui/library_view.rs`):** Retained translucent `with_alpha(colors.background, 0.8–0.85)` pills for format/page/series badges over artwork where `Tag::secondary()`'s opaque surface would obscure cover art.
- **`macos_dropdown_button` (`src/ui/settings_view.rs`):** Retained as a stateless `Button` + `DropdownMenu` wrapper rather than `Select<D>`, avoiding per-dropdown `Entity<SelectState<D>>` boilerplate for simple enum pickers while still using native `DropdownMenu` + `PopupMenuItem`.
- **`toolbar.rs` search bar wrapper:** Retained for macOS-style translucent `with_alpha(colors.surface, 0.6)` styling around native `Input`.
- **`PlatformScrollController` (`src/ui/scroll.rs`):** Retained for Linux/Windows inertial trackpad scrolling where GPUI's native backend does not synthesize momentum events.

---

## 5. Interaction & Visual Issues Discovered

1. **Missing Root Focus Restoration After Closing Dialogs (`src/main.rs`, `src/app/actions.rs`):**
   - Closing Series, Properties, Settings, or Confirm dialogs left `Yomu.focus_handle` unfocused (especially after Series dialog focused `InputState`), breaking root keyboard shortcuts (`Ctrl+F`, `/`, `Ctrl+A`, `Esc`) until the user clicked the window.
2. **Inconsistent Corner Radius on `32x32` "More Options" Icon Buttons (`src/ui/continue_reading.rs`, `src/ui/details.rs`):**
   - `hero-more-btn` and `details-more-menu-btn` used `props.radius` directly instead of `button_radius(props.radius, CONTROL_HEIGHT_ACTION)`, causing `CornerRounding::Rounded` (`12px`) to over-round `32x32` icon buttons relative to `28x28` / `32x32` buttons elsewhere.
3. **Grammar Inconsistency on Single-Volume Series Cards (`src/ui/library_view.rs`):**
   - `render_group_card` displayed `"1 volumes · Series"` instead of `"1 volume · Series"`.
4. **(From earlier pass, verified intact):** Reader header fading out while dropdowns were open, `view-mode-toggle` icon sizing, `details.rs` synopsis button alignment, `continue_reading.rs` empty section header, and `settings_view.rs` Vim/non-Vim shortcut labels.

---

## 6. Fixes Implemented

- Restored `window.focus(&self.focus_handle, cx)` on dialog close/accept/cancel in `src/main.rs` and `src/app/actions.rs`.
- Standardized `hero-more-btn` (`src/ui/continue_reading.rs`) and `details-more-menu-btn` (`src/ui/details.rs`) to `CONTROL_HEIGHT_ACTION` (`32px`) and `button_radius(props.radius, CONTROL_HEIGHT_ACTION)`.
- Fixed singular/plural formatting (`"1 volume · Series"`) in `src/ui/library_view.rs`.
- Added `app::keybindings::tests::test_closing_series_dialog_restores_root_focus` in `src/app/keybindings.rs`.

---

## 7. Files Modified

- `src/main.rs`
- `src/app/actions.rs`
- `src/app/keybindings.rs`
- `src/ui/continue_reading.rs`
- `src/ui/details.rs`
- `src/ui/library_view.rs`
- `NATIVE_COMPONENT_COVERAGE_AUDIT.md` (new report)

---

## 8. Test & Validation Results

All commands ran inside `devenv shell` after the final code edit and exited with code `0`:

| Command | Result |
| --- | --- |
| `devenv shell cargo fmt --all -- --check` | Passed (exit code `0`) |
| `devenv shell cargo check --all-targets` | Passed (exit code `0`) |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | Passed (exit code `0`) |
| `devenv shell cargo test --all-targets` | Passed: **198 passed, 0 failed, 2 ignored** (lib); **267 passed, 0 failed, 16 ignored** (bin) — **465 active tests passing** |

---

## 9. Remaining Limitations & Unverified Behavior

- **Live Wayland / Compositor Inspection:** Launching a live Wayland GUI window for interactive visual inspection was not performed in this headless agent session; compositor-level rendering, hover transitions, popover window-edge clamping, and live focus/pointer behavior on Wayland, macOS, and Windows remain **UNVERIFIED**.
