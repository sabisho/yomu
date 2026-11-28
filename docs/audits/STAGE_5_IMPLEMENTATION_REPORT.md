# Yomu — Stage 5: Architectural Refactoring & Maintainability Report

**Date:** 2026-11-25  
**Scope:** Stage 5 architectural cleanup, state decomposition, module extraction, shared persistence/spread logic, UI component normalization, and Tier 2/Tier 3 boundary enforcement.

---

## 1. Executive Summary

Stage 5 completed a controlled, non-disruptive architectural refactoring across all three tiers while preserving `#![forbid(unsafe_code)]`, zero new dependencies, and all Stage 1–4 reliability and performance invariants:

- **Application Orchestration Extracted from `src/main.rs`:** Relocated import pipeline, thumbnail cache clearing, data reset, theme management, appearance syncing, and layout-token helpers into `src/app/import.rs` and `src/app/theme_controller.rs`, shrinking `src/main.rs` from `1,606` lines to ~`1,040` lines.
- **State Decomposition:** Grouped cover cache-size state into `CoverSizeState` (`src/app/state.rs`) and made `src/tests.rs` imports explicit instead of relying on `src/main.rs` scope leakage.
- **Shared Persistence & Authoritative Spread Math:** Consolidated atomic temporary-file write, `sync_all`, bounded `atomic_replace`, and Unix parent-dir sync into `Library::write_bytes_atomically` (`src/library.rs`), reused by both `Library::save` and `ProgressStore::save`. Delegated free spread functions in `src/layout.rs` to `SpreadPlan`.
- **Tier Boundary & Native UI Cleanup:** Removed Tier 2's direct call to `crate::app::desktop::app_logo_image()` by passing `logo` through `SettingsViewProps`. Replaced manual `div()` text buttons and raw Unicode glyphs (`▶`, `←`, `⌵`/`▴`) in `continue_reading.rs` and `details.rs` with native GPUI Kit `Button` + `IconName` APIs, and removed duplicate `.gap_2()`.

The full validation matrix passed with exit code `0`: **433 active tests passing** (183 lib + 250 bin), `0` failed, and `18` ignored opt-in benchmarks (`451` total).

---

## 2. Original Architectural Findings & Validation Status

| Finding | Validation Status | Resolution |
|---|---|---|
| A. `Yomu` god-object & `src/main.rs` orchestration sprawl | **Confirmed & Improved** | Extracted `CoverSizeState`, `src/app/import.rs`, and `src/app/theme_controller.rs`; kept test-accessed fields intact to avoid churning 10k-line `src/tests.rs`. |
| B. Oversized source files (`main.rs`, `library.rs`, `reader.rs`, `library_view.rs`) | **Partially Addressed** | Reduced `src/main.rs` by ~560 lines; preserved `library.rs`, `reader.rs`, and `library_view.rs` module paths where splitting further would only move code without improving API boundaries. |
| C. Duplicated atomic persistence (`library.rs` vs `progress.rs`) | **Confirmed & Consolidated** | Extracted `Library::write_bytes_atomically` used by both `Library::save` and `ProgressStore::save`. |
| D. Spread calculation duplication (`src/layout.rs`) | **Confirmed & Consolidated** | Delegated `total_spreads`, `spread_index_for_page`, and `pages_for_spread` to `SpreadPlan`. |
| E. UI component duplication & raw Unicode glyphs | **Confirmed & Improved** | Replaced manual `div()` buttons and `▶`/`←` glyphs with native GPUI Kit `Button` + `IconName::Play`/`IconName::ArrowLeft`; removed duplicate `.gap_2()`. |
| F. Tier 2 -> Tier 3 boundary violation (`settings_view.rs`) | **Confirmed & Fixed** | Added `logo: Arc<RenderImage>` to `SettingsViewProps`, passed from `src/app/views/settings.rs`. |

---

## 3. Final Module Hierarchy

- **Tier 1 — Core Domain (`src/`):** `lib.rs`, `archive.rs`, `imaging.rs`, `layout.rs` (single authoritative `SpreadPlan`), `library.rs` (including `write_bytes_atomically`), `progress.rs`, `menu.rs`, `motion.rs`, `pagecache.rs`, `search.rs`, `selection.rs`, `util.rs`, `vim.rs`. Zero GPUI imports; `#![forbid(unsafe_code)]`.
- **Tier 2 — UI Presentation (`src/ui/`):** `components.rs`, `continue_reading.rs`, `cover_cache.rs`, `details.rs`, `library_view.rs`, `overlays.rs`, `reader.rs`, `scroll.rs`, `settings_view.rs`, `sidebar.rs`, `theme.rs`, `toolbar.rs`. Pure-Props presentation with zero direct calls into `src/app/`.
- **Tier 3 — Application Orchestration (`src/app/`, `src/main.rs`):**
  - `src/app/state.rs` — `Yomu`, `CoverSizeState`, caches, navigation router, theme watcher
  - `src/app/import.rs` — `import_dialog`, batched `import_paths`, `set_thumbnail_size`, `clear_thumbnail_cache`, `clear_all_data`
  - `src/app/theme_controller.rs` — `apply_theme`, `cycle_theme`, `set_theme_mode`, `set_color_scheme`, `reload_custom_themes`, `reset_settings`, `sync_appearance`, `border_px`/`radius_px`
  - `src/app/reader_controller.rs` — async cancellable reader init, decode admission, prefetch, gestures
  - `src/app/persistence.rs` — debounced autosave, `lock_unpoisoned`, 4-tier graceful shutdown
  - `src/app/actions.rs`, `src/app/keybindings.rs`, `src/app/desktop.rs`, `src/app/views/*.rs`
  - `src/main.rs` — binary entry point, window setup, `SettingsModal`, `Render for Yomu`

---

## 4. Integration Guide for Future Features

1. **Pure algorithms, persistence, or archive/image decoders:** Add to Tier 1 (`src/*.rs`) with unit tests runnable via `cargo test --lib`.
2. **New screens or visual widgets:** Add to Tier 2 (`src/ui/*.rs`) using native GPUI Kit components, `UiColors` tokens, and a dedicated `Props` struct with event callbacks (no `Entity<Yomu>` or `crate::app::*` imports).
3. **Async workflows, state mutations, or background tasks:** Add to Tier 3 (`src/app/*.rs` + `src/app/views/*.rs`), executing disk/archive I/O on `cx.background_executor()` with cancellation tokens and monotonic sequence guards.

---

## 5. Validation Results

Executed inside `devenv shell` after the final edit:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed |
| `devenv shell cargo check --all-targets` | `0` | Passed |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed (0 warnings) |
| `devenv shell cargo test --all-targets` | `0` | **433 passed, 0 failed, 18 ignored** (`yomu` lib: 183 passed / 2 ignored; `yomu` bin: 250 passed / 16 ignored) |

---

## 6. Remaining Architectural Debt & Next Steps

1. **`Yomu` test-coupled fields:** Fields accessed directly by `src/tests.rs` (e.g., `library_scroll`, `colors`, `save_seq`) remain directly on `Yomu`; migrating `tests.rs` to accessor methods would allow full encapsulation into `ScrollHandles`, `ThemeState`, and `PersistenceState`.
2. **Large single-file modules (`src/library.rs`, `src/ui/reader.rs`, `src/ui/library_view.rs`):** Left intact to preserve module stability; can be split into directory modules (`src/library/`, `src/ui/reader/`) when new major features (e.g., CB7/7z support) are added.
3. **Live Wayland Visual Verification:** Native `Button` icon/label replacements (`continue_reading.rs`, `details.rs`) and `SettingsViewProps::logo` rendering remain **UNVERIFIED** on a physical Wayland compositor (tested headlessly under `gpui_kit::TestAppContext`).
