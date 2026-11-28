# Yomu — Stage 3: UI & Functional Correctness Remediation Report

**Date:** 2026-11-25  
**Scope:** Stage 3 investigation, validation, and remediation of all 10 UI, keyboard, reader, import, and archive correctness issues from the architectural audit.

---

## 1. Executive Summary

All 10 Stage 3 findings were independently audited against the current codebase and existing regression suite:
- **9 issues were confirmed and fixed** across Batches A–C (`MangaDetails` tab switching, Reader HUD pill overlap, `advance_animations` viewport width, double-page `zoom_to` / `settle` with incomplete decoding, search shortcut scoping, Settings Enter key handling, Reader help overlay modality, conflicting `s` shortcut in `HELP`, and `archive::list_pages` primary error preservation).
- **1 issue (Issue 8 — Import `group_series` toggle) was determined to be intentional Phase 21 behavior** explicitly enforced by existing regression test `tests::test_folder_import_automatic_grouping_and_reimport_behavior` (`src/tests.rs:9789`), and was left unchanged.

The full validation matrix passed with exit code `0`: **431 active tests passing** (183 lib + 248 bin), `0` failed, and `18` ignored opt-in benchmarks (`449` total).

---

## 2. Original Findings & Validation Status

| # | Finding | Validation Status | Summary of Outcome |
|---|---|---|---|
| 1 | `MangaDetails` tabs do not switch content (`src/ui/details.rs`) | **Confirmed & Fixed** | Overview (tab 0) renders Metadata Grid + Progress Card; Info (tab 1) renders Added, Last Read, Marks, Source, and Location. |
| 2 | Reader `info` and `vim_status` HUD pills overlap (`src/ui/reader.rs`) | **Confirmed & Fixed** | `vim_status` offsets to `bottom(px(56.))` when `reader.show_info` is active. |
| 3 | `Reader::advance_animations` uses stale `self.viewport.width` (`src/ui/reader.rs`) | **Confirmed & Fixed** | Changed to `vp.width * self.zoom - vp.width`. |
| 4 | Search shortcuts (`Ctrl+F`, `/`, `Ctrl+K`) activate in non-library views (`src/app/keybindings.rs`) | **Confirmed & Fixed** | Scoped activation and `search_active` key handling strictly to `MainView::AllManga`. |
| 5 | Settings `Enter` key closes Settings overlay (`src/app/keybindings.rs`) | **Confirmed & Fixed** | Removed `"enter"` from `Overlay::Settings` dismissal keys while preserving `escape`, `q`, and `C-,`. |
| 6 | Reader help overlay (`reader.show_help`) leaks non-dismissal keys (`src/app/keybindings.rs`) | **Confirmed & Fixed** | Made `reader.show_help` strictly modal so only `escape`, `?`, and `q` dismiss it and all other keys are consumed. |
| 7 | Double-page `zoom_to` refuses when either page isn't decoded (`src/app/reader_controller.rs`, `src/ui/reader.rs`) | **Confirmed & Fixed** | Added `Reader::page_orig_size` falling back to `orig_sizes` in both `Reader::settle` and `Yomu::zoom_to`. |
| 8 | Import forces `group_series = true` (`src/main.rs`) | **Intentional Behavior / False Positive** | Existing Phase 21 test `test_folder_import_automatic_grouping_and_reimport_behavior` explicitly requires folder/series import to enable `group_series`. Preserved per test contract. |
| 9 | Conflicting `s` shortcut in `HELP` overlay (`src/ui/overlays.rs`) | **Confirmed & Fixed** | Updated Display & Zoom row to `"d / zs / v / w"` (`"Toggle double page, spread override (non-Vim: s), continuous, webcomics."`), matching `src/vim.rs` (`zs`) and `src/app/keybindings.rs` (`s`). |
| 10 | `archive::list_pages` masks primary ZIP/I/O error with RAR fallback (`src/archive.rs`) | **Confirmed & Fixed** | Fallback now returns the primary error when the alternate format also fails (preserving `NotFound`, `PermissionDenied`, and format-specific errors). |

---

## 3. Root Causes, Files Modified, and Implementation Details

### Batch A — Reader and Details UI
- **`src/ui/details.rs`:** `render_manga_details` rendered the Overview Metadata Grid and Progress Card unconditionally. Wrapped Overview content in `.when(props.selected_tab != 1, ...)` and added `.when(props.selected_tab == 1, ...)` rendering an Info card using `metadata_cell` and `yomu::util::format_date`.
- **`src/ui/reader.rs`:**
  - `render_reader`: Positioned `vim_status` at `div().absolute().bottom(px(56.)).left_0().right_0()` when `reader.show_info` is `true`, and `bottom_4()` otherwise.
  - `Reader::advance_animations`: Replaced `(self.viewport.width * self.zoom - vp.width).max(0.0)` with `(vp.width * self.zoom - vp.width).max(0.0)`.
  - `Reader::page_orig_size` & `Reader::settle`: Added `page_orig_size(&self, ix: usize) -> Option<(f32, f32)>` checking `self.images.get(&ix)` first and falling back to `self.orig_sizes`. Updated `settle` to use `page_orig_size` (with `left_orig.or(right_orig)` fallback for partially probed spreads).
- **`src/app/reader_controller.rs`:** Updated `Yomu::zoom_to` to use `reader.page_orig_size` in double-page and single-page modes.

### Batch B — Keyboard and Interaction Correctness
- **`src/app/keybindings.rs`:**
  - `on_library_key`: Gated `C-f` / `/` / `slash` / `C-k` and `self.search_active` handling on `matches!(self.active_view, MainView::AllManga)` (clearing stale `search_active` if active outside `AllManga`).
  - `on_overlay_key`: Removed `"enter"` from `Some(Overlay::Settings)` dismissal match so focused controls receive `Enter`.
  - `on_key`: Changed `if reader.show_help && matches!(...)` to `if reader.show_help { if matches!(...) { ... } return; }`.
- **`src/ui/overlays.rs`:** Updated `HELP` entry from `"d / s / v / w"` to `"d / zs / v / w"` with `(non-Vim: s)` clarification so standalone `s` is documented solely for Fit to Width in Vim mode.

### Batch C — Import and Archive Correctness
- **`src/archive.rs`:** Updated `list_pages` so `ArchiveFormat::Zip` and `ArchiveFormat::Rar` only adopt the fallback result on `Ok(pages)` and otherwise return the original `primary_err`.
- **`src/main.rs`:** Audited `ImportEvent::Finished` (`group_series = true`); confirmed it is an intentional Phase 21 invariant tested by `tests::test_folder_import_automatic_grouping_and_reimport_behavior`, so no change was made.

---

## 4. Regression Tests Added

1. `tests::test_manga_details_tabs_switch_rendered_content` (`src/tests.rs`) — switches `details_tab_index` between `0` and `1` and renders `render_details_screen`.
2. `ui::reader::tests::test_advance_animations_continuous_uses_passed_viewport_width` (`src/ui/reader.rs`) — verifies horizontal kinetic inertia uses current `vp.width` rather than stale `self.viewport.width`.
3. `app::reader_controller::tests::test_double_page_zoom_works_with_orig_sizes_when_images_incomplete` (`src/app/reader_controller.rs`) — verifies `zoom_to` succeeds in double-page and single-page modes from `orig_sizes` before images finish decoding.
4. `app::keybindings::tests::test_search_shortcut_scoped_to_library_view_only` (`src/app/keybindings.rs`) — verifies `C-f` and `/` do not activate search in `ContinueReading`, `Details`, or `Settings`, and activate in `AllManga`.
5. `app::keybindings::tests::test_settings_enter_does_not_close_and_escape_closes` (`src/app/keybindings.rs`) — verifies `Enter` leaves `Overlay::Settings` open and `Escape` closes it.
6. `app::keybindings::tests::test_reader_help_overlay_blocks_underlying_reader_actions` (`src/app/keybindings.rs`) — verifies `space`, `right`, `d`, `+` are blocked while `reader.show_help` is true, and `?` restores normal key handling.
7. `ui::overlays::tests::test_help_overlay_has_no_conflicting_s_shortcut` (`src/ui/overlays.rs`) — verifies standalone `s` appears only once in `HELP`.
8. `archive::tests::test_list_pages_preserves_primary_error_for_invalid_missing_and_permission` (`src/archive.rs`) — verifies missing `.cbz`, invalid `.cbz`, invalid `.cbr`, and `chmod 000` permission errors preserve their primary error.

---

## 5. Actual Validation Results

Executed inside `devenv shell` after the final edit:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed |
| `devenv shell cargo check --all-targets` | `0` | Passed |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed (0 warnings) |
| `devenv shell cargo test --all-targets` | `0` | **431 passed, 0 failed, 18 ignored** (`yomu` lib: 183 passed / 2 ignored; `yomu` bin: 248 passed / 16 ignored) |

---

## 6. Unresolved Issues, Visual Verification, and Stage 4 Recommendations

- **Unresolved / Preserved Design Choice:** Issue 8 (`group_series = true` on folder/series import) remains active per Phase 21 product design and `test_folder_import_automatic_grouping_and_reimport_behavior`. If user-override preservation is desired later, `Settings` would need an explicit `group_series_user_overridden: bool` or to only auto-enable when `library.is_empty()` before import.
- **Manual Visual Verification (UNVERIFIED on Wayland/X11):** Headless `gpui_kit::TestAppContext` tests do not verify compositor rendering. Visually inspect on a live desktop session:
  - `MangaDetails` Overview vs. Info tab layout and spacing.
  - Simultaneous `reader.show_info` pill (`bottom_4`) and `vim_status` pill (`bottom(px(56.))`) spacing.
  - `HELP` overlay shortcut table alignment.
- **Recommended Next Steps (Stage 4):**
  1. Decompose the `Yomu` god-object (`src/app/state.rs`) and relocate remaining `impl Yomu` blocks out of `src/main.rs`.
  2. Eliminate double I/O in `ProgressStore::save` and cache `ContinueReading` `directory_groups` output.
  3. Pass `app_logo_image()` via `SettingsViewProps` to restore strict Tier 2 -> Tier 3 decoupling in `src/ui/settings_view.rs`.
