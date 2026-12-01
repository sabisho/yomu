# Phase 2 Implementation Report — Native GPUI Kit & Design System Alignment

**Date:** 2026-11-30  
**Scope:** Phase 2 of [CONSOLIDATION_IMPLEMENTATION_PLAN.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/CONSOLIDATION_IMPLEMENTATION_PLAN.md) (`NAT-01`, `BEH-05`, `DES-01`–`DES-05`, `BEH-04` partial).

---

## 1. Findings Addressed

- **`NAT-01` (High) & `BEH-05` (Medium):** Migrated `help_overlay` from a custom modal scrim (`div().occlude()` + manual `EffectTransition`s) to native GPUI Kit `window.open_dialog(...)` (`Overlay::Help` + `help_dialog_content`).
- **`DES-01` (High):** Replaced hardcoded corner radii (`px(8.)`, `px(6.)`, `px(10.)`) and `cx.theme().radius_lg` in Settings with `px(self.radius_px())`, `props.radius`, and `button_radius(...)`.
- **`DES-02` (Medium):** Added `border_px: f32` to `MangaDetailsProps` and replaced hardcoded `.border_1()` on cover and metadata cards with `BorderSize`-aware borders.
- **`DES-03` (Medium):** Verified `Kbd::new(Keystroke)` in GPUI Kit 0.11.0 accepts only a single `Keystroke`, so `Kbd` is retained for single-keystroke hints (`toolbar.rs`) and `Tag::secondary()` is retained consistently for multi-key shortcut descriptions (`overlays.rs`, `settings_view.rs`).
- **`DES-04` (Low):** Replaced hardcoded `px(22.)` and `px(4.)` on `collections-sort-btn` with `CONTROL_HEIGHT_TOOLBAR` and `button_radius(props.radius, CONTROL_HEIGHT_TOOLBAR)`.
- **`DES-05` (Low) & `BEH-04` (Medium, partial):** Adopted `toolbar_icon_button` in `reader_header` (`reader-header-prev-btn`, `reader-header-next-btn`, `reader-fullscreen-toggle`), applied `CONTROL_HEIGHT_TOOLBAR` to `reader-back-btn`, applied `button_radius(radius, px(40.))` to `lateral_turners`, and aligned `hero-continue-btn` and `details-continue-btn` with `CONTROL_HEIGHT_PRIMARY` + `button_radius(...)`.

---

## 2. Files Modified

- [src/ui/overlays.rs](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs) — Replaced `help_overlay` custom scrim/animation with `help_dialog_content(colors)` and added `Overlay::Help`.
- [src/ui/components.rs](file:///home/sabisho/Projects/yomu/src/ui/components.rs) — Removed unused `overlay_shade` helper.
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs) — Added `Yomu::open_help_dialog` using `window.open_dialog(...)` with `Close` footer, `on_close` cleanup, and focus restoration.
- [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs) — Routed `Overlay::Help` (`escape` | `?` | `q`), non-Vim `?`, and `Action::ToggleHelp` to `open_help_dialog` / `close_overlay_window`; updated the three reader help tests to wrap `Root::new` and assert against `Overlay::Help`.
- [src/ui/reader_state.rs](file:///home/sabisho/Projects/yomu/src/ui/reader_state.rs), [src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs), [src/app/theme_controller.rs](file:///home/sabisho/Projects/yomu/src/app/theme_controller.rs), [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs) — Removed obsolete `Reader::show_help`, `ReaderProps::border_px`, `ReaderProps::radius_xl_px`, and `Yomu::radius_xl_px`.
- [src/ui/reader.rs](file:///home/sabisho/Projects/yomu/src/ui/reader.rs) — Removed `help_overlay` rendering; adopted `toolbar_icon_button`, `CONTROL_HEIGHT_TOOLBAR`, and `button_radius(radius, px(40.))`.
- [src/app/views/settings.rs](file:///home/sabisho/Projects/yomu/src/app/views/settings.rs) & [src/ui/settings_view.rs](file:///home/sabisho/Projects/yomu/src/ui/settings_view.rs) — Wired `px(self.radius_px())` through `SettingsViewProps`, `settings_card`, `macos_dropdown_button`, `render_tab_advanced`, and `render_tab_about`.
- [src/app/views/details.rs](file:///home/sabisho/Projects/yomu/src/app/views/details.rs) & [src/ui/details.rs](file:///home/sabisho/Projects/yomu/src/ui/details.rs) — Wired `border_px` and aligned `details-continue-btn` with `CONTROL_HEIGHT_PRIMARY` + `button_radius`.
- [src/ui/continue_reading.rs](file:///home/sabisho/Projects/yomu/src/ui/continue_reading.rs) — Aligned `hero-continue-btn` with `CONTROL_HEIGHT_PRIMARY` + `button_radius`.
- [src/ui/sidebar.rs](file:///home/sabisho/Projects/yomu/src/ui/sidebar.rs) — Updated `collections-sort-btn` to use `CONTROL_HEIGHT_TOOLBAR` and `button_radius`.
- [src/ui/theme.rs](file:///home/sabisho/Projects/yomu/src/ui/theme.rs) — Scoped `UiColors::is_light` to `#[cfg(test)]` alongside `is_dark`.
- [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs) — Updated `overlay_kind` for `Overlay::Help` and `macos_dropdown_button` test call for the new `radius` parameter.

---

## 3. Native Components Adopted & Custom Code Removed

- **Adopted:** `window.open_dialog` (`Dialog`) for the Reader Shortcuts (`?`) modal; `toolbar_icon_button` in `reader_header`.
- **Removed:** Custom `help-overlay-scrim-backdrop` (`div().occlude()` + 4 manual pointer/scroll `stop_propagation` handlers + dual `EffectTransition` wrappers), `overlay_shade`, `Reader::show_help`, `ReaderProps::radius_xl_px`, `ReaderProps::border_px`, and `Yomu::radius_xl_px`.

---

## 4. Verification Results

All validation commands were executed in `devenv shell` after the final edit and exited with **code 0**:

- `devenv shell cargo fmt --all -- --check` — **PASS** (exit 0)
- `devenv shell cargo check --all-targets` — **PASS** (exit 0)
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **PASS** (exit 0)
- `devenv shell cargo test --all-targets` — **PASS** (exit 0):
  - `src/lib.rs` unit tests: **223 passed, 0 failed, 16 ignored** (perf benchmarks)
  - `src/main.rs` binary/UI tests: **284 passed, 0 failed** (including `test_reader_help_overlay_blocks_underlying_reader_actions`, `test_help_overlay_blocks_pointer_and_scroll_events_on_reader`, `test_reader_header_toolbar_and_help_overlay_roundtrip`, and `test_help_overlay_has_no_conflicting_s_shortcut`)
  - **Total active tests passing:** **507**
- **Live Wayland Runtime Verification:** **UNVERIFIED** (headless test environment only; visual verification of `Dialog` backdrop/animation and `CornerRounding::None` / `BorderSize::None` on Wayland remains to be checked on a live compositor).

---

## 5. Remaining Issues

- **Phase 3 (not started):** `DUP-01`–`DUP-08`, `BEH-03` (tooltip/shortcut text alignment), `ARCH-03` (dead/unconsumed state), `ARCH-04` (UI-thread `path.exists()`), and full removal of `Yomu::overlay` (`ARCH-01` remainder).
