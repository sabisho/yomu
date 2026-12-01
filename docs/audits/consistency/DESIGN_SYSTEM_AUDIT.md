# Yomu — Design System Audit

**Audit Date:** 2026-11-30  
**Intended Design Language:** Modern macOS HIG two-pane desktop application with semantic theme tokens (`UiColors` + `gpui_kit::component::Theme`), user-configurable `CornerRounding` and `BorderSize`, and a centralized sizing/spacing scale in `src/ui/components.rs`.

---

## 1. Centralized Design Tokens (`src/ui/components.rs` & `src/ui/theme.rs`)

- **Control Heights:** `CONTROL_HEIGHT_TOOLBAR` (28px), `CONTROL_HEIGHT_ACTION` (32px), `CONTROL_HEIGHT_PRIMARY` (36px), `TOOLBAR_HEIGHT` (52px).
- **Icon Scale:** `ICON_SIZE_COMPACT` (14px), `ICON_SIZE_STANDARD` (16px), `ICON_SIZE_LARGE` (20px).
- **Spacing Scale:** `SPACE_SM` (8px), `SPACE_MD` (12px).
- **Radius Helper:** `button_radius(app_radius, control_height)` clamps button corner radius to `<= 25%` of height.
- **Color Tokens (`UiColors`):** `background`, `surface`, `border`, `foreground`, `muted`, `accent`, `danger`, `danger_hover`, `widget_opacity`.

---

## 2. Confirmed Design System Deviations

### `DES-01` (High) — Settings View Hardcodes Corner Radii and Uses `radius_lg` Instead of `radius_px`
- **Locations:**
  - `src/app/views/settings.rs:34` (`radius: cx.theme().radius_lg`) vs all other views (`shell.rs:27`, `library.rs:332`, `continue_reading.rs:20`, `details.rs:51`, `reader.rs:672`) passing `px(self.radius_px())`.
  - `src/ui/settings_view.rs:201` (`settings_card`: `.rounded(px(8.))`, ignoring `props.radius`).
  - `src/ui/settings_view.rs:252` (`macos_dropdown_button`: `.rounded(ButtonRounded::Size(px(6.)))`).
  - `src/ui/settings_view.rs:780, 799, 816` (`render_tab_advanced` buttons: `.rounded(ButtonRounded::Size(px(6.)))`).
  - `src/ui/settings_view.rs:884` (`render_tab_about` logo container: `.rounded(px(10.))`).
- **Impact:** Changing `CornerRounding` to `None` (0px) in Settings leaves Settings cards, dropdowns, and buttons rounded at 8px/6px while the rest of the app becomes square.
- **Canonical Solution:** Pass `px(self.radius_px())` to `SettingsViewProps`, use `props.radius` for `settings_card`, and use `button_radius(props.radius, ...)` for `macos_dropdown_button` and Advanced tab buttons.

### `DES-02` (Medium) — Manga Details Hardcodes `.border_1()` Instead of `border_px`
- **Locations:**
  - `src/ui/details.rs:123, 282, 302, 377` (hardcoded `.border_1()`).
  - Compare `src/ui/continue_reading.rs:118-120, 291-294` and `src/ui/library_view.rs:573-577, 875-879` which use `props.border_px` (`BorderSize::None | Thin | Thick`).
- **Impact:** Setting `Card Border Thickness` to `None` or `Thick` in Settings has no effect on the Manga Details cover or metadata cards.
- **Canonical Solution:** Add `pub border_px: f32` to `MangaDetailsProps` and gate borders with `.when(props.border_px > 0.0, |s| s.border(px(props.border_px))...)`.

### `DES-03` (Medium) — Inconsistent Keyboard Shortcut Badge Component (`Kbd` vs `Tag`)
- **Locations:**
  - `src/ui/toolbar.rs:138` uses `Kbd::new(...)` for the search shortcut.
  - `src/ui/overlays.rs:199` (`help_overlay`) uses `Tag::secondary().child(*keys)`.
  - `src/ui/settings_view.rs:750` (`render_tab_shortcuts`) uses `Tag::secondary().child(shortcut)`.
- **Impact:** Keyboard shortcuts look like status tags in Help/Settings and like keycaps in the Toolbar. (Note: `Kbd` takes a single `Keystroke`, whereas Help/Settings display multi-key descriptions like `"Ctrl+K or /"`, so `Kbd` is appropriate for single keystrokes while `Tag` or a keycap-styled helper is used for prose ranges.)

### `DES-04` (Low) — Hardcoded Button Dimensions & Radii in Sidebar Sort Button
- **Locations:** `src/ui/sidebar.rs:266-270` (`collections-sort-btn`: `.with_size(Size::Size(px(22.))).rounded(ButtonRounded::Size(px(4.)))`).
- **Comparison:** `toolbar_icon_button` uses `CONTROL_HEIGHT_TOOLBAR` (28px) and `button_radius(app_radius, CONTROL_HEIGHT_TOOLBAR)`.
- **Canonical Solution:** Use `button_radius(props.radius, px(22.))` (or a named `CONTROL_HEIGHT_COMPACT` constant if 22px is intentional for sidebar group headers).

### `DES-05` (Low) — Reader Header & Lateral Turners Bypass `toolbar_icon_button` & Mix Sizing
- **Locations:**
  - `src/ui/reader.rs:309-319, 341-350, 360-369, 508-515` construct `Button::new(...)` manually instead of `toolbar_icon_button`.
  - `src/ui/reader.rs:540-562` (`lateral_turners`) hardcode `px(40.)` and `px(72.)` hover zones and pass raw `radius` instead of `button_radius(radius, px(40.))`.
  - `src/ui/continue_reading.rs:220-230` and `src/ui/details.rs:228-242` use `.rounded(ButtonRounded::Medium)` on primary CTAs instead of `button_radius(props.radius, CONTROL_HEIGHT_PRIMARY)` used by `render_empty_library_state` (`src/ui/components.rs:139-140`).

### `DES-06` (Low) — Surface Alpha & Border Alpha Values Vary Ad-Hoc Across Cards
- **Locations:**
  - `src/ui/continue_reading.rs:117` (`with_alpha(colors.surface, 0.7)`)
  - `src/ui/details.rs:125, 281, 301, 376` (`0.4`, `0.5`, `0.6`, `0.5`)
  - `src/ui/library_view.rs:572, 874` (`with_alpha(colors.surface, 0.5)`)
  - `src/ui/settings_view.rs:202` (`with_alpha(colors.surface, 0.65)`)
  - `src/ui/toolbar.rs:130` (`with_alpha(colors.surface, 0.6)`)
  - `src/ui/reader.rs:698` (`with_alpha(props.colors.surface, 0.35)`)
- **Assessment:** Minor visual variance (`Subjective design improvement` / low-priority token opportunity).

### `DES-07` (Low) — `UiColors` vs `KitTheme` Dual Color Token Access
- **Locations:** `src/ui/theme.rs:20-57`
- **Details:** `UiColors` exposes 9 fields (`background`, `surface`, `border`, `foreground`, `muted`, `accent`, `danger`, `danger_hover`, `widget_opacity`), while native GPUI Kit components read `cx.theme()` directly. `UiColors.widget_opacity` is only used in `src/ui/overlays.rs:241`.
- **Assessment:** `UiColors` is a clean `Copy` value for pure-props views, so keeping it is justified; only `widget_opacity` is nearly unused.
