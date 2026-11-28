# Yomu — Stage 2: UI Responsiveness & Non-Blocking I/O Report

**Date:** 2026-11-25  
**Scope:** Stage 2 audit and remediation of UI-thread blocking filesystem, archive, and CPU-bound operations across `src/app/`, `src/ui/`, `src/main.rs`, and `src/library.rs`.

---

## 1. Executive Summary

All Stage 2 primary targets and newly discovered UI-thread bottlenecks were audited, validated, and resolved across four batches (A–D) under `#![forbid(unsafe_code)]` with zero new dependencies:

- **Primary Issue A (Settings Cover Cache Size):** Hardened Stage 1's `refresh_cover_cache_size` with in-flight deduplication (`cover_bytes_scanning`), explicit error tracking (`cover_bytes_error` -> `"Unavailable"`), `DataDirs::try_cache_size_bytes()` returning `Result<u64>`, and cache invalidation/refresh across `set_thumbnail_size`, `clear_thumbnail_cache`, `clear_all_data`, and `import_paths`.
- **Primary Issue B (Non-Blocking Reader Initialization):** Removed synchronous `detect_archive_format` and `RarSession::open` from `Reader::new`, and removed synchronous `book.path.exists()` from `open_book`. Moved existence checking, `archive::list_pages`, archive format detection, and `RarSession::open` into a single cancellable background task (`init_cancel: Arc<AtomicBool>`) with stale-result rejection and clean resource drop on cancellation or book switching.
- **Additional UI-Thread Bottlenecks (Batch C):** Eliminated $O(N^2)$ `position()` index lookups during `LibraryRowCache` rebuilds in `render_all_manga_view` (replaced with a single `HashMap<&str, usize>`), and replaced full-library sorting in `render_continue_reading_view` with a zero-allocation $O(N)$ top-4 scan for the Up Next queue and $O(N \log K)$ `select_nth_unstable_by_key` for Recently Added.

The full validation matrix passed with exit code `0`: **423 active tests passing** (182 lib + 241 bin), `0` failed, and `18` ignored opt-in benchmarks (`441` total).

---

## 2. Original Findings & Validation Results

| # | Finding | Validation Status | Resolution |
|---|---|---|---|
| A | Settings `render_settings_content` / `DataDirs::cache_size_bytes` | **Confirmed (Stage 1 baseline hardened)** | Stage 1 removed sync traversal from `render_settings_content`; Stage 2 added scan deduplication, `try_cache_size_bytes()` error surfacing, and invalidation on `set_thumbnail_size` & `import_paths`. |
| B | `Reader::new` synchronous `detect_archive_format` & `RarSession::open` | **Confirmed** | Moved all archive detection, existence checks, page listing, and `RarSession::open` into `open_book`'s cancellable background initialization pipeline. |

---

## 3. Additional UI-Thread Blocking & CPU Audit

All filesystem, archive, and expensive collection operations in `src/app/`, `src/ui/`, and `src/main.rs` were audited and classified:

### Class A — Confirmed UI-Thread Blocking / Expensive Operations Fixed
1. **`open_book` synchronous `book.path.exists()` (`src/app/reader_controller.rs:39`):** Performed synchronous `stat` on the UI thread before opening a book. Moved into the background initialization task in Batch B.
2. **`render_all_manga_view` $O(N^2)$ book index lookup (`src/app/views/library.rs:513-535`):** Scanned `self.library.books().iter().position(...)` per book on `LibraryRowCache` rebuild. Replaced with a $O(N)$ `HashMap<&str, usize>` index.
3. **`render_continue_reading_view` full-library sort per frame (`src/app/views/continue_reading.rs:57-58, 173-174`):** Sorted all in-progress books every render frame to take 4 items, and sorted all books to take `grid.cols` items. Replaced with $O(N)$ zero-allocation top-4 selection and `select_nth_unstable_by_key`.

### Class B — Potentially Expensive Operations (Audited / Noted for Future Stages)
1. **`render_continue_reading_view` `directory_groups` (`src/app/views/continue_reading.rs:98-171`):** When `group_series` is enabled, `directory_groups` still groups all books per frame. Left untouched in Stage 2 to avoid adding another cache layer outside scope; candidate for Stage 3+ view-model caching.

### Class C — Intentionally Synchronous & Demonstrably Safe Operations
1. **`actions.rs:46` (`book.path.exists()`) & `actions.rs:469` (`path.exists()`):** Single `stat` syscall triggered only on explicit user right-click or "Reveal in File Manager" click, never in render loops.
2. **`state.rs:310` (`obsolete_tracking_file.exists()`):** Runs once during `Yomu::with_dirs` startup initialization.
3. **`desktop.rs:67, 78, 90`:** Runs only via the `--install-desktop` CLI subcommand before any GUI event loop.
4. **`persistence.rs` (`save_library_sync`, `save_progress_sync`, `#[cfg(test)]`):** `#[allow(dead_code)]` test-only helpers; production persistence uses `cx.background_executor()`.

---

## 4. Root Causes, Files Modified, and Architectural Decisions

### Files Modified
- `src/library.rs` — Added `DataDirs::try_cache_size_bytes(&self) -> Result<u64>` and `try_dir_size_recursive`.
- `src/app/state.rs` — Added `cover_bytes_scanning`, `cover_bytes_error`, `invalidate_cover_cache_size`, and deduplicated `refresh_cover_cache_size`.
- `src/app/views/settings.rs` — Surfaced `"Unavailable"` on `cover_bytes_error`, `"Calculating…"` while `None`, and added regression tests.
- `src/main.rs` — Wired cover cache-size invalidation/refresh in `set_thumbnail_size`, `clear_thumbnail_cache`, `clear_all_data`, and `ImportEvent::Finished`.
- `src/ui/reader.rs` — Removed `detect_archive_format` and `RarSession::open` from `Reader::new`; added `init_cancel: Option<Arc<AtomicBool>>`.
- `src/app/reader_controller.rs` — Refactored `open_book` into a cancellable background `ReaderInitPayload` pipeline (`reader_initialized`), wired `cleanup_current_reader` cancellation, and added regression tests.
- `src/app/views/library.rs` — Replaced $O(N^2)$ `.position()` scan during `LibraryRowCache` rebuild with `HashMap<&str, usize>`.
- `src/app/views/continue_reading.rs` — Replaced full-library sorts with $O(N)$ top-4 selection and $O(N \log K)$ `select_nth_unstable_by_key`.

### Background Execution, Cancellation & Resource Lifecycle
- **Settings Cache Scan:** Uses `cx.background_executor()` with `cover_bytes_scanning` deduplication and monotonic `cover_bytes_seq` stale-result rejection. No detached threads or custom pools.
- **Reader Initialization:** `open_book` spawns a single background task on `cx.background_executor()` carrying `init_cancel: Arc<AtomicBool>`. `cleanup_current_reader()` sets `init_cancel = true` whenever the user closes the reader, opens another book, clears all data, or quits.
- **RAR Thread Affinity:** `RarSession::open(&path)` spawns its dedicated UnRAR worker thread on the background executor, keeping `!Send` `unrar::OpenArchive` confined to that worker. If cancelled before `reader_initialized` attaches `rar_session` to `Reader`, `Option<Arc<RarSession>>` is dropped immediately, closing the `SyncSender` channel and joining/terminating the worker cleanly.
- **Missing vs. Corrupt Archives:** If the background init task detects `NotFound` (`"missing from disk"`), `reader_initialized` closes the loading reader, restores the window title, and shows a toast (preserving existing UX and `missing_file_disables_file_actions_and_reports_it`). Existing-but-corrupted/empty archives display the reader's error screen (`reader.error`).

---

## 5. Regression Tests Added

1. `app::views::settings::tests::test_settings_cache_size_dedup_invalidation_and_stale_rejection` (`src/app/views/settings.rs`) — verifies duplicate scan suppression while `cover_bytes_scanning` is active, stale-sequence rejection after invalidation, and `cover_bytes_error` on unreadable directories (Unix).
2. `app::reader_controller::tests::test_reader_new_performs_no_sync_archive_io_and_open_book_handles_missing_async` (`src/app/reader_controller.rs`) — verifies `Reader::new` performs zero sync archive I/O and `open_book` handles missing files asynchronously with toast recovery.
3. `app::reader_controller::tests::test_open_book_cancels_on_close_and_rejects_stale_init_on_switch` (`src/app/reader_controller.rs`) — verifies `close_book` and rapid `open_book` book switching set `init_cancel` and reject stale `reader_initialized` callbacks.

---

## 6. Full Validation Results

Executed inside `devenv shell` after the final edit:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed |
| `devenv shell cargo check --all-targets` | `0` | Passed |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed (0 warnings) |
| `devenv shell cargo test --all-targets` | `0` | **423 passed, 0 failed, 18 ignored** (`yomu` lib: 182 passed / 2 ignored; `yomu` bin: 241 passed / 16 ignored) |

---

## 7. Remaining Risks, Limitations & Manual Visual Verification

- **Wayland / Desktop Visual Verification (UNVERIFIED):** All UI tests ran headlessly via `gpui_kit::TestAppContext`. The following behaviors are **implemented and headlessly tested**, but remain **UNVERIFIED** visually on a physical Wayland/X11/macOS/Windows compositor:
  - Reader loading spinner (`reader_loading`) appearance during slow network/disk CBR/CBZ initialization.
  - Settings `"Calculating…"` and `"Unavailable"` cache-size labels in the Advanced tab.
- **Deferred Work:** `directory_groups` caching in `render_continue_reading_view` (Class B) and non-responsiveness UI/keybinding bugs remain for Stage 3+.
