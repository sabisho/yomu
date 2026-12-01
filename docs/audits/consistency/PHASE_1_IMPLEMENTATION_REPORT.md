# Phase 1 Implementation Report — Consistency Consolidation

**Date:** 2026-11-30  
**Scope:** Phase 1 of [CONSOLIDATION_IMPLEMENTATION_PLAN.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/CONSOLIDATION_IMPLEMENTATION_PLAN.md) (`BEH-01`, `BEH-02`, `NAT-05`, `ARCH-01` partial, `ARCH-02`, `ARCH-05`).

---

## 1. Findings Addressed

- **`BEH-01` (High) & `NAT-05` (Medium):** Unified Settings Modal and Sidebar Collections scrolling with the rest of the application's UI scrollables using `PlatformScrollController` + `ScrollBounce::scroll_wheel(false)`.
- **`BEH-02` (Medium):** Guarded `check_stillness_timeout` in `Yomu::render` behind `is_awaiting_release()` and separated `collections_scroll_controller` from `library_scroll_controller`.
- **`ARCH-02` (High):** Removed the dead `MainView::Settings` variant and its unreachable shell/keybinding/state branches; `Overlay::Settings` via `window.open_dialog` is now the single source of truth for Settings.
- **`ARCH-01` (High, partial):** Removed the redundant `PropertiesDialog` payload struct (`title`, `rows`) from `Overlay::Properties`, converting it to a unit variant.
- **`ARCH-05` (Low):** Removed the duplicate `if self.overlay.is_some()` guard in `open_settings_window`, the unused `save_seq = 0` parameter/field in `LibraryRowCache`, and the dead `"pdf"` branch in `book_format_label`.

---

## 2. Files Modified

- [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs) — Added `on_scroll` / `on_mouse_down` handlers to `SettingsModal::render`, generalized `schedule_stillness_check` and added `handle_ui_scroll`, updated `Yomu::render` to step both `library_scroll_controller` and `collections_scroll_controller` with `is_awaiting_release()` guards, reset `library_scroll_controller` on Settings open/close, and removed the duplicate `self.overlay.is_some()` guard.
- [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs) — Added `collections_scroll_controller` and `collections_stillness_seq`, updated `current_scroll_handle()` to return `settings_scroll` when `Overlay::Settings` is active, and removed `MainView::Settings` arms.
- [src/app/views/shell.rs](file:///home/sabisho/Projects/yomu/src/app/views/shell.rs) — Added `.scroll_wheel(false)` to `sidebar-collections-bounce`, wired `sidebar-collections-scroll-host` `on_scroll`/`on_mouse_down` to `handle_ui_scroll(..., true, cx)`, routed `main-view-content` `on_scroll` through `handle_ui_scroll(..., false, cx)`, and removed `MainView::Settings` branches.
- [src/ui/sidebar.rs](file:///home/sabisho/Projects/yomu/src/ui/sidebar.rs) — Removed `MainView::Settings`.
- [src/ui/overlays.rs](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs) — Removed `PropertiesDialog` struct and converted `Overlay::Properties` to a unit variant.
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs) — Updated `open_properties_dialog` for unit `Overlay::Properties`.
- [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs) — Updated `Overlay::Properties` match arm and removed `MainView::Settings` arms.
- [src/ui/library_view.rs](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs) & [src/app/views/library.rs](file:///home/sabisho/Projects/yomu/src/app/views/library.rs) — Removed unused `save_seq` from `LibraryRowCache` and dead `"pdf"` branch from `book_format_label`.
- [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs) — Updated `Overlay::Properties` and `MainView::Settings` test references, and added `phase1_settings_modal_and_collections_scroll_consistency`.

---

## 3. Architectural Decisions & Shared Implementations Reused

- **Reused `PlatformScrollController` & `ScrollBounce`:** Instead of introducing a separate scroll controller for Settings or Collections, `Yomu::handle_ui_scroll` and `Yomu::schedule_stillness_check` parameterize `is_collections: bool` over the existing `PlatformScrollController` and `ScrollHandle` infrastructure.
- **Preserved Specialized Reader Scrolling:** `ReaderScrollHandle`, `Reader::kinetic`, and `Reader::on_wheel` were left completely untouched.
- **Single Settings Representation:** `Overlay::Settings` (backed by GPUI Kit `window.open_dialog` + `SettingsModal`) is the sole Settings state; `current_scroll_handle()` now explicitly returns `settings_scroll` when `Overlay::Settings` is active.

---

## 4. Verification Results

All validation commands were executed in `devenv shell` after the final edit and exited with **code 0**:

- `devenv shell cargo fmt --all -- --check` — **PASS** (exit 0)
- `devenv shell cargo check --all-targets` — **PASS** (exit 0)
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **PASS** (exit 0)
- `devenv shell cargo test --all-targets` — **PASS** (exit 0):
  - `src/lib.rs` unit tests: **223 passed, 0 failed, 16 ignored** (perf benchmarks)
  - `src/main.rs` binary/UI tests: **284 passed, 0 failed** (including new `tests::phase1_settings_modal_and_collections_scroll_consistency`)
  - **Total active tests passing:** **507**
- **Live Wayland Runtime Verification:** **UNVERIFIED** (headless test environment; manual Wayland scroll/bounce verification in Settings Modal and Sidebar Collections is still needed on a live compositor).

---

## 5. Remaining Issues & Deviations

- **`ARCH-01` (Remaining):** `Yomu::overlay` still mirrors GPUI Kit's `Dialog` stack for `Confirm`, `Series`, `Properties`, and `Settings` so `on_overlay_key`, `confirm_accept`, and `save_series_dialog` can dispatch synchronously. Full elimination of `Yomu::overlay` is deferred until `help_overlay` is migrated to `window.open_dialog` in Phase 2 (`NAT-01`).
- **Phase 2 & Phase 3:** Not started (`DES-01`..`DES-05`, `NAT-01`, `DUP-01`..`DUP-08`, `ARCH-03`, `ARCH-04` remain for their respective phases).
