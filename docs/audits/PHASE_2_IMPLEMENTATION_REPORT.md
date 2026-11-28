# Phase 2 Implementation Report — Dead Code, Dependency & Test Hygiene

**Date:** 2026-11-25  
**Scope:** Phase 2 of the full-codebase audit — removal of genuinely unused code, elimination of unnecessary `#[allow(...)]` attributes, Cargo/target configuration cleanup, vendored file pruning, test helper consolidation, RAII temp-directory hygiene, and documentation accuracy.

---

## 1. Verified Audit Findings

All Phase 2 candidates were verified against both production and test targets before modification:

- **Genuinely Unused Items (Zero Callers):** Confirmed unused across all targets: `OverlayStyle`, `macos_sidebar_bg`, unused sizing/spacing/radius tokens (`CONTROL_HEIGHT_SEGMENT`, `ICON_SIZE_ACTION`, `ICON_SIZE_EMPTY`, `SPACE_2XS`, `SPACE_XS`, `SPACE_LG`, `SPACE_XL`, `SPACE_2XL`, `RADIUS_XS`, `RADIUS_SM`, `RADIUS_MD`, `RADIUS_LG`, `RADIUS_XL`), `SidebarProps::scroll_handle`, `Yomu::sidebar_scroll`, `Yomu::widget_surface`, `Yomu::overlay_recently_closed`, `Yomu::library_order`, `Yomu::with_window`, `Yomu::current_view_title`, `CLICK_GUARD`, `SCROLL_CATCH_GUARD`, `Yomu::cycle_fit`, `Yomu::prompt_remove_books`, `Yomu::prompt_remove_selected`, `BoundedCoverCache::{remove, clear}`, `DataDirs::cover_dir_for_size`, `default_color_scheme`, `default_true`, `DecodeAdmissionController::admit_active`, `vim::Action::Message`, `archive::is_junk`, and unused imports in `src/main.rs`, `src/ui/components.rs`, `src/ui/overlays.rs`, `src/ui/sidebar.rs`, `src/ui/theme.rs`, and `src/app/state.rs`.
- **Actively Used Items with Stale `#[allow(dead_code)]` (Retained & Un-suppressed):** `ResponsiveGrid::cols` (used in `continue_reading.rs`, `library.rs`, and `tests.rs`), `Yomu::set_border_size`, `Yomu::set_corner_rounding`, `CONTROL_HEIGHT_PRIMARY`, `ICON_SIZE_LARGE`, `SettingsTab::to_index`, `ThemeFileMetadata`, `custom_theme_metadata`, `custom_theme_fingerprint`, `PlatformScrollController::is_awaiting_release`, `ConfirmAction`, `SeriesDialog`, and `Overlay`.
- **Test-Only Items Compiled into Production (Gated with `#[cfg(test)]`):** `Yomu::open_settings`, `Yomu::close_overlay`, `Yomu::on_library_pinch`, `Yomu::library_pinch_accum`, `Yomu::last_context_menu_book`, `Yomu::navigate_forward`, `Yomu::radius_lg_px`, `Yomu::reset_zoom`, `Yomu::save_library_sync`, `Yomu::save_progress_sync`, `SettingsTab::from_index`, `BoundedCoverCache::{insert_item, len, is_empty, capacity, remove_key}`, `search_shortcut_str`, `inner_radius`, `segmented_button`, `PlatformScrollController::is_animating`, `UiColors::is_dark`, and `layout::{total_spreads, spread_index_for_page, pages_for_spread}` (moved into `layout::tests`).

---

## 2. Dead Code & Allowances Removed or Retained

### Removed
- **`src/main.rs`:** Removed `#[allow(unused_imports)]`, 20+ unused imports (`PopupAnchor..PopupOptions`, `Animation`, `AnimationExt`, `ease_out_quint`, `Anchor`, `AnyWindowHandle`, `Decorations`, `ElementId`, `FocusHandle`, `Focusable`, `FontWeight`, `ObjectFit`, `Rgba`, `ScrollHandle`, `Size`, `Subscription`, `WindowKind`, `anchored`, `canvas`, `deferred`, `img`, `relative`), `widget_surface`, `overlay_recently_closed`, and `library_order`.
- **`src/app/mod.rs` & `src/app/state.rs`:** Removed `CLICK_GUARD`, `SCROLL_CATCH_GUARD`, `with_window`, `current_view_title`, and unused `sidebar_scroll`.
- **`src/app/reader_controller.rs`:** Removed `cycle_fit`.
- **`src/app/actions.rs`:** Removed `prompt_remove_books` and `prompt_remove_selected`.
- **`src/ui/overlays.rs`:** Removed `OverlayStyle` and stale `#[allow(dead_code)]` on `ConfirmAction`, `SeriesDialog`, `Overlay`, and `SettingsTab::to_index`.
- **`src/ui/sidebar.rs` & `src/app/views/shell.rs`:** Removed `SidebarProps::scroll_handle` and stale `#[allow(dead_code)]` on `MainView`.
- **`src/ui/components.rs`:** Removed 13 unused design tokens (`CONTROL_HEIGHT_SEGMENT`, `ICON_SIZE_ACTION`, `ICON_SIZE_EMPTY`, `SPACE_2XS`, `SPACE_XS`, `SPACE_LG`, `SPACE_XL`, `SPACE_2XL`, `RADIUS_XS`, `RADIUS_SM`, `RADIUS_MD`, `RADIUS_LG`, `RADIUS_XL`) and `macos_sidebar_bg`.
- **`src/ui/cover_cache.rs`:** Removed unused `remove` and `clear` methods.
- **`src/library.rs`, `src/pagecache.rs`, `src/archive.rs`, `src/vim.rs`:** Removed `DataDirs::cover_dir_for_size`, `default_color_scheme`, `default_true`, `DecodeAdmissionController::admit_active`, `is_junk`, and `vim::Action::Message`.

### Retained Allowances (With Justification)
- `src/app/state.rs` (`custom_theme_path`, `theme_status`), `src/app/theme_controller.rs` (`reload_custom_themes`), `src/ui/theme.rs` (`load_custom_themes`): Use `#[cfg_attr(test, allow(dead_code))]` because they are actively used in production (`#[cfg(not(test))] watch_custom_theme_file`) but excluded under `#[cfg(test)]`.
- `src/ui/overlays.rs` (`ConfirmAction::RemoveSelected`, `PropertiesDialog` / `Overlay::Properties`): Retained `#[allow(dead_code)]` with comments because UI integration tests construct `RemoveSelected` and inspect `PropertiesDialog.rows`.
- Existing `#[allow(clippy::too_many_arguments)]` / `#[allow(clippy::type_complexity)]` and test-only `#[allow(clippy::permissions_set_readonly_false)]` were left untouched (UI signature refactoring is out of scope for Phase 2).

---

## 3. Dependency, Build & Vendor Configuration

- **`Cargo.toml`:**
  - Moved `gpui-kit` `test-support` feature from `[dependencies]` (`features = ["gpui-fast"]`) to `[dev-dependencies]` (`features = ["test-support", "gpui-fast"]`), ensuring release and production binary builds do not compile `test-support`.
  - Target-gated `zune-jpeg`'s `x86` feature under `[target.'cfg(any(target_arch = "x86", target_arch = "x86_64"))'.dependencies]`, while keeping `features = ["std"]` in `[dependencies]` for `aarch64-linux` compatibility.
- **`devenv.nix` & `flake.nix`:** Updated stale `# GPUI Kit 0.7.3` comments to `# GPUI Kit 0.9.0`.
- **`.cargo/config.toml`:** Verified `target-cpu=x86-64-v3` is already scoped to `[target.'cfg(target_arch = "x86_64")']` and does not affect `aarch64-linux`.
- **Vendored Dependencies (`vendor/`):**
  - Removed unreferenced `vendor/gpui-component/Cargo.lock`, `vendor/gpui-component/Cargo.toml.orig`, `vendor/unrar/Cargo.lock`, and `vendor/unrar/Cargo.toml.orig`.
  - Preserved all licenses (`LICENSE-APACHE`, `LICENSE-MIT`), `YOMU_PATCHES.md`, `README.md`, `src/`, `locales/`, and `vendor/unrar/{examples,tests,data}` referenced by `vendor/unrar/Cargo.toml`.

---

## 4. Test Infrastructure & Documentation

- **Shared RAII Test Directory (`src/app/mod.rs`):** Added `#[cfg(test)] pub(crate) mod test_support` with `TestDir` (implementing `Deref<Target = Path>`, `AsRef<Path>`, and `Drop`) and `test_dirs(tag)`, replacing duplicated `test_dirs` helpers in `src/app/persistence.rs`, `src/app/reader_controller.rs`, and `src/app/keybindings.rs` so all temp directories are cleaned up automatically.
- **RAII `Fixture` Cleanup (`src/tests.rs`):** Added `root: PathBuf` + `impl Drop for Fixture` and extracted `create_fixture_root(tag)` across `fixture_mixed`, `fixture`, `fixture_with_pages`, and `empty_fixture`.
- **Ignored Benchmarks (`src/tests.rs`):** Added explicit `#[ignore = "..."]` explanations to `perf_cache_hit_vs_miss_transition` and `perf_real_world_presentation_and_navigation_breakdown`.
- **Documentation Updated:**
  - [`docs/architecture.md`](../../docs/architecture.md): Removed deleted modules (`collections.rs`, `collections_view.rs`, `history_view.rs`, `views/collections.rs`, `views/history.rs`) and documented `progress.rs`, `cover_cache.rs`, `import.rs`, and `theme_controller.rs`.
  - [`src/AGENTS.md`](../../src/AGENTS.md): Replaced `collections.rs` with `progress.rs`.
  - [`docs/agent-handoff.md`](../../docs/agent-handoff.md): Updated `tikv-jemallocator` version to `"0.7.0"` and removed stale `collections.rs`/`history.rs` references.

---

## 5. Exact Validation Results

Executed inside `devenv shell`:
- `devenv shell cargo fmt --all -- --check` — **exit code 0**
- `devenv shell cargo check --bin yomu` (without `test-support`) — **exit code 0**
- `devenv shell cargo check --all-targets` — **exit code 0**
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `devenv shell cargo test --all-targets` — **exit code 0**
  - `yomu` lib unit tests: **188 passed, 0 failed, 2 ignored**
  - `yomu` bin UI/integration tests: **253 passed, 0 failed, 16 ignored**
  - **Total:** **441 active tests passing**, 0 failed, 18 ignored benchmarks (matches Phase 1 baseline exactly).
- `devenv shell cargo build --release --bin yomu` (without `test-support`) — **exit code 0** (4m 13s)

---

## 6. Remaining Technical Debt & Limitations

- **`aarch64-linux` & Non-Linux Targets:** Cross-compilation for `aarch64-linux`, macOS, and Windows was not executed in this local `x86_64-linux` shell; `Cargo.toml` target gating was verified by inspection and `x86_64-linux` builds.
- **UI Presentation & Animation Phases (Phases 3–5):** Custom `div()` UI patterns, `Settings` / `Select` / `Kbd` / `Badge` / `Link` component adoption, and `PlatformScrollController` animation refinements remain for subsequent phases.
