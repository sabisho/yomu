# Yomu — Phase G.1 Implementation Report: Quick UX Fixes

**Date:** 2026-12-01  
**Scope:** Mode-aware `?` Help overlay, keycap consistency, and duplicate back-button removal on the Details screen.

---

## 1. Changes Implemented

1. **Mode-Aware `?` Help Overlay ([`src/ui/overlays.rs`](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs), [`src/app/actions.rs`](file:///home/sabisho/Projects/yomu/src/app/actions.rs)):**
   - Replaced static `HELP` with `help_sections(vim_mode: bool)` (`HELP_VIM` vs `HELP_STANDARD`) and updated `help_dialog_content(colors, vim_mode)` (wired from `open_help_dialog` via `self.is_vim_enabled()`).
   - Non-Vim mode (`vim_mode == false`) now displays only active standard bindings (`Arrows`, `Space / Shift+Space`, `PgDn / PgUp`, `Home / End`, `Tab`, `+ / - / 0`, `d / s / v / w`, `i / f, F11 / Esc`), removing unavailable Vim chords (`j/k/h/l`, `gg/G`, `m[a]`, `zh/z1`, `zt/zz/zb`, `zs`, `zi/zo`, `q`).
2. **Keycap Component Consistency & `Kbd` API Assessment ([`src/ui/overlays.rs`](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs)):**
   - Inspected `gpui-component 0.11.0`'s `Kbd` (`vendor/gpui-component/src/kbd.rs`): `Kbd::new(stroke: Keystroke)` only accepts a single `Keystroke` and cannot render multi-key Vim chords (`gg`, `[N]G`, `m[a]`, `zt`) or mouse/gesture labels (`Ctrl+Wheel`, `Pinch`, `Drag`).
   - Aligned `help_dialog_content` with `settings_view.rs::shortcut_chips` by using `Tag::secondary().small().child(k)`.
3. **Deduplicated Back Navigation on `Details` Screen ([`src/app/views/shell.rs`](file:///home/sabisho/Projects/yomu/src/app/views/shell.rs), [`src/ui/details.rs`](file:///home/sabisho/Projects/yomu/src/ui/details.rs), [`src/app/views/details.rs`](file:///home/sabisho/Projects/yomu/src/app/views/details.rs)):**
   - Updated `MainToolbarProps.can_go_back` to `self.open_group.is_some() || in_details` and updated `MainToolbar`'s `on_back` callback to call `navigate_back(cx)` when in `MainView::Details(_)` (preserving `exit_group(cx)` in library groups).
   - Removed the redundant in-page `details-back-btn` from `render_manga_details`, while preserving `details-not-found-back` in the `Empty` fallback.

---

## 2. Regression Tests & Validation

- **Targeted Tests (`task-928`):**
  - `ui::overlays::tests::test_help_overlay_adapts_to_vim_mode`: **ok**
  - `ui::overlays::tests::test_help_overlay_has_no_conflicting_s_shortcut`: **ok** (verifies both `vim_mode = true` and `vim_mode = false`)
  - `tests::test_phase_g1_details_toolbar_back_navigation`: **ok**
- **Full Validation Matrix (`devenv shell`):**
  - `cargo fmt --all -- --check`: **exit 0**
  - `cargo check --all-targets --all-features`: **exit 0**
  - `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
  - `cargo test --all-targets`: **515 passed, 0 failed** (`223` lib + `292` bin; `20` ignored benchmarks; `535` total)
  - `cargo build --release`: **exit 0**
- **Limitations:** Visual layout of the updated `?` Help modal and `Details` toolbar on a live Wayland compositor was verified via `TestAppContext` layout bounds (`group-back`) rather than live compositor screenshots.
