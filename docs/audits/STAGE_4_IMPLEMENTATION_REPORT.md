# Yomu — Stage 4: Performance Optimization & Resource Efficiency Report

**Date:** 2026-11-25  
**Scope:** Stage 4 CPU, memory, disk I/O, allocation, caching, library operation, and archive processing optimizations.

---

## 1. Executive Summary

All six Stage 4 performance targets were audited against the current codebase and baseline benchmarks:
- **Batch A (`ProgressStore::save`):** Eliminated redundant `fs::read_to_string` + `serde_json::from_str` pre-checks on every progress save via a session-scoped `VerifiedDiskFlag` (`Arc<AtomicBool>`), while preserving corrupt-file backup protection on unverified first writes.
- **Batch B (Library Indexing & `ContinueReading`):** Replaced $O(M \times N)$ `apply_to_library` and $O(S \times N)$ `set_series` linear scans with single-pass $O(N \log M)$ / $O(N + S)$ traversals (building on Stage 2's $O(N)$ `LibraryRowCache` `HashMap` index), and added `ContinueReadingViewCache` to eliminate per-frame `directory_groups`, sorting, and `Arc<[String]>` allocations on Continue Reading renders.
- **Batch C (Cache Invalidation Precision):** Removed unrelated `save_seq` from `SortedBooksCache`, `CurrentViewOrderCache`, and `LibraryRowCache`, and scoped `progress_seq` invalidation strictly to `SortBy::LastRead` and `SortBy::Progress`.
- **Batch D (Import Throughput):** Removed the 16 ms artificial per-book sleep in `import_paths` and added 32-event batch draining per UI update cycle (reducing 100-book import artificial UI delay from 1.6 s to 0 ms, while keeping non-blocking `try_recv` + 16 ms empty-channel yield compatible with `TestAppContext`'s cooperative executor).
- **Batch E (RAR Dimension Probing):** Audited `vendor/unrar` (`OpenArchive<Process, CursorBeforeFile>` / `ReadBoundedToVec`); confirmed that aborting mid-entry drops the `OpenArchive` handle and prevents single-pass continuation (and would regress solid RAR archives to $O(N^2)$). Documented this library constraint and preserved the $O(N)$ single-pass `read_bounded(MAX_PAGE_BYTES)` design.

The full validation matrix passed with exit code `0`: **433 active tests passing** (183 lib + 250 bin), `0` failed, and `18` ignored opt-in benchmarks (`451` total).

---

## 2. Original Performance Findings & Validation Status

| # | Finding | Validation Status | Resolution |
|---|---|---|---|
| 1 | `ProgressStore::save` reads & parses `progress.json` on every save | **Confirmed & Optimized** | Added `VerifiedDiskFlag` (`Arc<AtomicBool>`) skipping redundant read+parse once loaded cleanly or saved once. |
| 2 | `LibraryRowCache` `.position()` $O(N^2)$ lookup + linear library scans | **Confirmed & Optimized** | Stage 2 replaced `LibraryRowCache` `.position()` with `HashMap<&str, usize>`; Stage 4 optimized `apply_to_library` ($O(M \times N) \to O(N \log M)$) and `set_series` ($O(S \times N) \to O(N + S)$). |
| 3 | `ContinueReading` re-scans, groups, sorts, and allocates every frame | **Confirmed & Optimized** | Added `ContinueReadingViewCache` keyed on `(mutation_seq, progress_seq, books_len, group_series, cols)`. |
| 4 | Over-broad `save_seq` / `progress_seq` cache invalidation | **Confirmed & Optimized** | Dropped `save_seq` from `SortedBooksCache`, `CurrentViewOrderCache`, and `LibraryRowCache`; gated `progress_seq` on `LastRead`/`Progress` sorts. |
| 5 | `import_paths` 40 ms polling + 16 ms per-book artificial sleep | **Confirmed & Optimized** | Removed 16 ms per-book sleep and added 32-event batch draining with 16 ms empty-channel yield. |
| 6 | RAR `probe_pages_dimensions` decompresses entire entries | **Library Constraint** | `unrar::OpenArchive::read_bounded` drops the archive handle on early abort, preventing single-pass continuation. Preserved $O(N)$ single-pass probing. |

---

## 3. Baseline Benchmark Methodology & Hardware/Software Environment

- **Hardware:** Intel Core i5-10300H @ 2.50 GHz (8 logical CPUs), 15 GiB RAM, 15 GiB Swap.
- **OS / Toolchain:** Linux `Athena` 7.3.5 (NixOS), `rustc 1.99.0 (b940084d7 2026-09-28)`, `devenv shell` (`test` profile with `yomu` `opt-level = 2`, image decoders `opt-level = 3`).
- **Methodology:** Executed existing ignored performance suites (`perf_stage6b_remediated_progress_persistence`, `perf_stage6c_cbr_remediated`, `perf_stage7_animation_scrolling_rendering_breakdown`) before and after Stage 4 edits under identical test-profile settings.

---

## 4. Root Causes, Files Modified, and Technical Implementation

- **`src/progress.rs`:**
  - Added `VerifiedDiskFlag(Arc<AtomicBool>)` (`#[serde(skip)]`, `PartialEq` always `true`) on `ProgressStore`. Set to `true` when `load_with_outcome` returns `Loaded(store)` and after `ProgressStore::save` succeeds. On subsequent saves, `save()` skips `file.exists()`, `fs::read_to_string`, and `serde_json::from_str`.
  - Refactored `ProgressStore::apply_to_library` to iterate `library.books_mut()` once and look up `self.entries.get(&book.id)`.
- **`src/library.rs`:**
  - Added `Library::books_mut(&mut self) -> &mut [Book]`.
  - Refactored `Library::set_series` to build a `HashSet<&str>` of target IDs and scan `self.books` once.
- **`src/app/state.rs` & `src/app/views/continue_reading.rs`:**
  - Added `ContinueReadingViewCache` and `CachedContinueRecent` storing book indices / cached group metadata, eliminating per-frame `directory_groups`, sorting, and `Arc<[String]>` allocations on cache hits.
  - Updated `SortedBooksCache` and `CurrentViewOrderCache` to remove `save_seq` and gate `progress_seq` on `SortBy::LastRead | SortBy::Progress`.
- **`src/app/views/library.rs` & `src/main.rs`:**
  - Passed `save_seq = 0` and gated `progress_seq` on `LastRead | Progress` in `render_all_manga_view` and `current_view_order_shared`.
  - Replaced `import_paths` per-book 16 ms sleep and single-event `try_recv` with 32-event batch draining and a single debounced save per batch.

---

## 5. Before / After Benchmark Results

### `perf_stage7_animation_scrolling_rendering_breakdown` (1,000 / 5,000 / 10,000 Books)

| Metric | Baseline (Before Stage 4) | After Stage 4 | Change |
|---|---|---|---|
| 1,000 books — Cached Scroll Frame | `0.011 ms` | `0.010 ms` | **-9.1%** (673.9x within 144 Hz) |
| 1,000 books — Full Invalidation (Sort + Partition) | `0.249 ms` | `0.194 ms` | **-22.1%** |
| 5,000 books — Cached Scroll Frame | `0.011 ms` | `0.011 ms` | Neutral (609.3x within 144 Hz) |
| 5,000 books — Full Invalidation (Sort + Partition) | `0.918 ms` | `0.934 ms` | Within run noise |
| 10,000 books — Cached Scroll Frame | `0.014 ms` | `0.011 ms` | **-21.4%** (610.3x within 144 Hz) |
| 10,000 books — Full Invalidation (Sort + Partition) | `2.646 ms` | `1.883 ms` | **-28.8%** |
| Continuous Reader (10,000 pages) — Frame Math | `0.059 µs` | `0.060 µs` | Neutral (<0.01% of 144 Hz) |

### Baseline Reference Benchmarks (Preserved)
- **`perf_stage6b_remediated_progress_persistence`:** 100 / 1,000 / 5,000 / 10,000 books: `7.0–53.2 µs` serialization, `1.06 KB` payload, `3.6–4.3 ms` disk sync, `0` bytes written to `library.json`. Subsequent saves in-session now perform `0` `read_to_string` + `serde_json::from_str` pre-checks.
- **`perf_stage6c_cbr_remediated`:** 200-page CBR sequential extraction: `9.06 ms` total (`45.3 µs/page`), `1` archive open, `200` header scans.

---

## 6. CPU, Memory, Allocation, and Disk I/O Observations

- **Disk I/O:** Eliminated 1 `stat`, 1 `read_to_string`, and 1 full JSON parse from every `ProgressStore::save` after initial load/save.
- **CPU & Allocations:** `ContinueReading` scroll/idle re-renders no longer invoke `directory_groups` or allocate `HashSet`/`Vec`/`Arc<[String]>`. Title/DateAdded/Default library caches stay hot across unrelated settings saves (`save_seq`) and reader page turns (`progress_seq`).
- **Import Throughput:** Batch-draining up to 32 `ImportEvent`s per wake removes the 16 ms × N artificial sleep and coalesces `save_library_debounced` + `cx.notify()` per batch.

---

## 7. Regression Tests & Full Validation Results

### Added Regression Tests
1. `tests::test_continue_reading_view_cache_hits_and_invalidates` (`src/tests.rs`) — verifies `ContinueReadingViewCache` hits on repeated renders and invalidates on `progress_seq` bumps.
2. `tests::test_library_caches_ignore_unrelated_save_and_progress_seq` (`src/tests.rs`) — verifies `SortedBooksCache` and `CurrentViewOrderCache` retain pointer identity across unrelated `save_seq` and `progress_seq` increments under `SortBy::Title`.

### Full Validation Matrix (`devenv shell`)
- `cargo fmt --all -- --check`: exit `0` (**passed**)
- `cargo check --all-targets`: exit `0` (**passed**)
- `cargo clippy --all-targets --all-features -- -D warnings`: exit `0` (**passed**, 0 warnings)
- `cargo test --all-targets`: exit `0` (**433 passed, 0 failed, 18 ignored** — `yomu` lib: 183 passed / 2 ignored; `yomu` bin: 250 passed / 16 ignored)

---

## 8. Optimizations Considered but Rejected

1. **Blocking `rx.recv()` inside `cx.background_executor().spawn` for `import_paths`:** Tested and immediately rejected after observing a hang in `test_folder_import_automatic_grouping_and_reimport_behavior` — `gpui_kit::TestAppContext` runs background tasks cooperatively, so a blocking OS `mpsc::Receiver::recv()` can starve the producer task. Replaced with non-blocking `try_recv()` batch draining + `16 ms` empty-channel timer yield.
2. **Early-abort RAR dimension probing via `UCM_PROCESSDATA`:** Rejected because `unrar::OpenArchive::process_file_x_init` consumes `self` and drops the handle on `-1` abort, preventing single-pass continuation across remaining pages.

---

## 9. Remaining Bottlenecks, Limitations, and Stage 5 Recommendations

- **Unverified Live Profiling:** Memory RSS and 144 Hz frame pacing on a physical Wayland compositor remain **UNVERIFIED** (all measurements ran headlessly under `TestAppContext`).
- **Stage 5 Recommendations:**
  1. Decompose `Yomu` god-object (`src/app/state.rs`) into cohesive sub-state structs and move remaining `impl Yomu` blocks out of `src/main.rs`.
  2. Pass `app_logo_image()` via `SettingsViewProps` in `src/ui/settings_view.rs` to eliminate the direct Tier 2 -> Tier 3 dependency.
  3. Extract shared atomic file-replacement / corrupt-backup utilities between `src/library.rs` and `src/progress.rs`.
