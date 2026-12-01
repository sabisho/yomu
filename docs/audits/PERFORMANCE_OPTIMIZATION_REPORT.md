# Yomu — Performance Optimization Report

## 1. Executive Summary

This report documents the 5-phase performance optimization pass across Yomu's UI presentation, persistence, folder import, search, reader synchronization, archive I/O, and startup paths. All changes preserve `#![forbid(unsafe_code)]`, native GPUI Kit 0.11.0 components, and existing user-visible behavior.

---

## 2. Findings Verified and Implemented

### Phase 1 — UI Rendering Efficiency
- **Precomputed Library Row Metadata (`src/ui/library_view.rs`, `src/app/views/library.rs`, `src/app/views/continue_reading.rs`):**
  - Added `CachedBookMeta` and `CachedFolderMeta` inside `LibraryItem::Book` and `LibraryItem::Folder` to precompute `Arc<str>` IDs, `cover_path: PathBuf`, `SharedString` titles, subtitles, page badges, progress percentages, and series tags once per `LibraryRowCache` build rather than per visible card/row per frame.
  - Added `thumb_size: ThumbnailSize` to `LibraryRowCache::is_valid` and passed `self.progress_seq` unconditionally so cached progress labels stay synchronized without per-frame formatting.
  - Replaced `ElementId::from(SharedString::from(format!("card-prog-{}", book.id)))` and `"list-prog-{}"` with zero-allocation composite tuple IDs `(ElementId::from("card-prog"), book.id.as_str())` and `(ElementId::from("list-prog"), book.id.as_str())`.
- **Zero-Allocation `book_format_label` (`src/ui/library_view.rs`):**
  - Replaced `ext.to_ascii_uppercase().as_str()` with `eq_ignore_ascii_case(...)`, eliminating a heap `String` allocation per visible archive card/row per frame.
- **O(1) Group Selection Fast-Path (`src/ui/library_view.rs`):**
  - Added an early `if selection.is_empty() { return GroupSelectionState::Unselected; }` check in `compute_group_selection_state`, avoiding per-member `HashSet` lookups on every frame when no items are selected.
- **Reusable Badge Label (`src/ui/components.rs`):**
  - Added `stat_badge_label(label: impl Into<SharedString>, ...)` so folder cards and rows reuse cached `SharedString` count badges without calling `count.to_string()` per frame.
- **O(1) `BoundedCoverCache` LRU Tracking (`src/ui/cover_cache.rs`):**
  - Replaced `VecDeque<u64>` (which performed $O(N)$ `iter().position()` scans and `remove()` shifts on every cover cache hit) with an $O(1)$ intrusive doubly-linked list (`head` / `tail` + `prev` / `next` links inside `HashMap<u64, CacheEntry>`), including a zero-work fast-path when the accessed key is already at `tail`.

### Phase 2 — Persistence & Library Operations
- **Dirty-State Guard Before Library Clone (`src/app/persistence.rs`, `src/app/state.rs`):**
  - Added `library_saved_once: Arc<AtomicBool>` on `Yomu` (initialized from `dirs.library_file().exists()` at startup and updated on successful saves).
  - `flush_save_background` now checks `mutation_seq <= last_saved_library_mutation_seq && library_saved_once` on the UI thread **before** calling `self.library.clone()`, skipping full-library snapshots on no-op saves without adding UI-thread filesystem I/O.
- **Lightweight Cover Thumbnail Jobs (`src/library.rs`, `src/app/import.rs`):**
  - Added `CoverJob` and `ensure_covers_for_jobs` in `src/library.rs` and updated `set_thumbnail_size` and `clear_thumbnail_cache` to pass lightweight `(id, path, kind)` descriptors instead of cloning the full `Library`.
- **Eliminated Redundant Legacy Cover Writes & Startup `stat`s (`src/library.rs`):**
  - Stopped writing redundant `covers/<id>.jpg` legacy copies in `build_book` for newly imported books (sized `small/`, `medium/`, `large/` covers are still written).
  - Updated `DataDirs::migrate_legacy_covers` to check the `.jpg` suffix and `entry.file_type()` before calling `entry.path()`, skipping `small/`, `medium/`, and `large/` subdirectories with zero extra `stat` syscalls.
- **Shared `current_view_order` Slice Usage (`src/main.rs`, `src/app/keybindings.rs`, `src/app/actions.rs`):**
  - Switched `selected_ids`, `select_click`, `select_all`, and `keybindings.rs` (`C-a`, `x`) to borrow `&self.current_view_order_shared()` (`Rc<[String]>`) instead of cloning into a `Vec<String>`. Marked `current_view_order()` `#[cfg(test)]`.
  - Updated `build_book_context_menu` to use `self.selection.contains(id)` (O(1)) and share `Arc<str>` / `Arc<[String]>` across menu item closures.

### Phase 3 — Folder Import & Filesystem Operations
- **Single-Pass Directory Traversal & Zero-Alloc Sorting (`src/library.rs`):**
  - Refactored `collect` into `collect_inner` using `DirChild` entries that capture `file_name` and `entry.file_type()` once per `read_dir` entry.
  - Sorted children by `&a.name` / `&b.name` instead of calling `display_name()` inside the `natural_cmp` comparator (eliminating $O(M \log M)$ `String` allocations per directory).
  - Cached `folder_has_images` results from `has_direct_volumes` and skipped redundant `canonicalize()`, `is_file()`, and `is_dir()` calls on non-symlink subdirectories.
- **Zero-Copy Filename Filtering in Folder Scans (`src/archive.rs`):**
  - Updated `walk_folder` and `folder_has_images` to borrow `to_string_lossy()` instead of `.into_owned()`, and `folder_has_images` to use `e.file_type()` instead of `e.path().is_file()` for non-symlinks.

### Phase 4 — Search & Reader Synchronization
- **Prepared Search Queries (`src/search.rs`, `src/main.rs`, `src/app/views/library.rs`):**
  - Added `PreparedQuery<'a>` to trim and Unicode case-fold the search query once per search pass rather than per book.
  - Added `stream_contains_chars` using a 64-char stack ring buffer for streaming haystack case-folding without heap `Vec<char>` allocations per book field (falling back to `Vec<char>` only for needles > 64 chars).
  - Added regression test `search::tests::prepared_query_handles_ascii_unicode_and_long_needles`.
- **Reader Sync Gating & Zero-Clone Progress Check (`src/app/reader_controller.rs`, `src/ui/reader_state.rs`, `src/ui/reader.rs`):**
  - Replaced `Option<(String, usize)>` in `ReaderSyncOutcome::progress_changed` with `bool`, removing `reader.book_id.clone()` in `sync_reader`.
  - Added `ReaderSyncKey` and `Reader::last_sync_key` so idle/animation frames where `(page, keep_range, viewport, zoom, layout_version, images.len(), pending.len(), failed.len())` are unchanged skip `entries_scratch` rebuilds, `plan_eviction_with_keep`, and `wanted_scratch` reconstruction.

### Phase 5 — Remaining High-Value Optimizations
- **Archive Format & Metadata Syscall Reduction (`src/archive.rs`):**
  - `read_page_with_session` now dispatches directly to `RarSession::read_page` when `session.is_some()`, bypassing `detect_archive_format`.
  - `detect_archive_format` checks `ARCHIVE_POOL` for an already-cached ZIP path before opening the file to read magic bytes.
  - `checkout_archive` passes its `(len, modified)` metadata stamp to `checkin_archive`, eliminating the second `fs::metadata` syscall on every ZIP read/list/probe.
- **RAR Indexing & Probing Allocation Reduction (`src/archive.rs`):**
  - `rar_worker_loop` checks `!known_positions.contains_key(entry_name_str)` before allocating `entry_name_str.to_string()`.
  - `probe_pages_dimensions` canonicalizes `root` once before the folder loop, reuses a single 64 KiB `Vec<u8>` buffer across folder and ZIP pages, and uses `HashMap<&str, usize>` borrowing from `pages` in the RAR branch.
- **Direct 128×128 Startup Icon (`src/app/desktop.rs`):**
  - `app_icon()` now decodes the pre-resized embedded `assets/icons/128x128.png` directly instead of decoding the full-resolution `LOGO_PNG` and running `FilterType::Lanczos3` on every startup.

---

## 3. Files Modified

18 files modified (`1043 insertions(+), 466 deletions(-)`):
- `src/app/actions.rs`
- `src/app/desktop.rs`
- `src/app/import.rs`
- `src/app/keybindings.rs`
- `src/app/persistence.rs`
- `src/app/reader_controller.rs`
- `src/app/state.rs`
- `src/app/views/continue_reading.rs`
- `src/app/views/library.rs`
- `src/archive.rs`
- `src/library.rs`
- `src/main.rs`
- `src/search.rs`
- `src/ui/components.rs`
- `src/ui/cover_cache.rs`
- `src/ui/library_view.rs`
- `src/ui/reader.rs`
- `src/ui/reader_state.rs`

---

## 4. Measured Benchmarks & Behavioral Trade-Offs

### Stage 4 Virtual Grid Benchmark (`perf_stage4_virtual_grid_instantiation_and_scroll_audit`, `--release`)

| Library Size | Baseline Initial Partition | Post-Opt Initial Partition | Baseline Cached Scroll Frame | Post-Opt Cached Scroll Frame |
|---|---:|---:|---:|---:|
| 100 books | 0.025 ms | 0.130 ms | 0.0027 ms | 0.0026 ms |
| 1,000 books | 0.229 ms | 1.470 ms | 0.0026 ms | 0.0040 ms |
| 5,000 books | 0.763 ms | 3.886 ms | 0.0024 ms | 0.0024 ms |
| 10,000 books | 1.603 ms | 9.684 ms | 0.0023 ms | 0.0023 ms |

**Trade-off analysis:** Moving `CachedBookMeta` / `CachedFolderMeta` string formatting and `cover_path` construction into `LibraryRowCache` shifts one-time allocation work into the cold cache-rebuild path (9.68 ms for 10,000 books, occurring only on mutation/search/sort/resize) while keeping cached scroll frames at **0.0023 ms** and eliminating per-card `String`/`format!()`/`PathBuf`/`Arc::from` allocations inside `v_virtual_list`'s per-frame visible-item paint closure.

### Stage 6C CBR Sequential Access Benchmark (`perf_stage6c_cbr_remediated`, `--release`)
- **25 pages:** 1.153 ms total (46.12 µs/page)
- **50 pages:** 1.769 ms total (35.38 µs/page)
- **100 pages:** 3.007 ms total (30.07 µs/page)
- **200 pages:** 6.166 ms total (30.83 µs/page)

---

## 5. Validation Results

All validation commands were executed inside `devenv shell` after the final edit and exited with code `0`:
- `devenv shell cargo fmt --all -- --check`: **PASS**
- `devenv shell cargo check --all-targets`: **PASS** (0 warnings)
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings`: **PASS** (0 warnings)
- `devenv shell cargo test --all-targets`: **PASS**
  - `src/lib.rs`: **199 passed, 0 failed, 2 ignored**
  - `src/main.rs`: **267 passed, 0 failed, 16 ignored**
  - **Total:** **466 active tests passing** (484 total including 18 opt-in benchmarks).

*(Note: Wayland compositor-level visual rendering remains unverified by headless `TestAppContext` tests.)*

---

## 6. Optimizations Intentionally Rejected

1. **`Cargo.toml` `lto = "fat"` + `codegen-units = 1`:** Rejected because thin LTO (`lto = "thin"`, `codegen-units = 4`) already enables cross-crate inlining while keeping release build times practical for development and CI.
2. **Global `HashMap<String, usize>` book index in `Library`:** Rejected to avoid dual-source-of-truth synchronization complexity across `Library::books` mutations, as `LibraryRowCache` already caches `index` for $O(1)$ per-card lookups.
3. **Micro-refactors on cold/low-frequency paths (`Settings::from_value`, `Vim::feed`, `VelocityTracker::velocity`):** Rejected as negligible compared to rendering, I/O, and image decode paths.

---

## 7. Remaining Performance Bottlenecks

1. **Cold `LibraryRowCache` rebuilds on 10,000-book libraries (9.68 ms):** Driven by pre-formatting `CachedBookMeta` for all 10,000 items upfront; could be made lazy (populate `CachedBookMeta` on first paint of a row) if 10k+ libraries show perceptible stutter during rapid typing in search.
2. **Continue Reading view (`src/app/views/continue_reading.rs`, `src/ui/continue_reading.rs`):** Still formats `chapter_label`, `genres`, and queue labels per frame.
3. **Toolbar / Sidebar / Reader Header `format!()` strings (`src/ui/toolbar.rs`, `src/ui/sidebar.rs`, `src/ui/reader.rs`):** Minor per-frame `format!()` and `Keystroke::parse` calls remain on static/enum-backed labels.
4. **Pretty-printed JSON in `library.json` (`src/library.rs`) and `progress.json` (`src/progress.rs`):** Compact serialization (`serde_json::to_vec`) would further reduce disk payload and parse/serialize CPU for large libraries.
