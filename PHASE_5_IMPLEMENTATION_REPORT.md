# Phase 5 — Deep Correctness, Concurrency & Resource-Lifetime Audit Implementation Report

**Date:** 2026-11-29  
**Scope:** Library index integrity, async task cancellation, archive & image resource lifetimes, pagecache admission concurrency, book removal during active reading, and long-session stability.  
**Baseline (post-Phase 4):** 482 active tests passing (208 lib + 274 bin; 18 ignored).

---

## 1. Components Audited & Verified Issues

1. **Library Index Integrity (`src/library.rs`) — Verified Sound**
   - Audited every mutation path on `Library::books`: `books_mut(&mut self) -> &mut [Book]` is only called in `ProgressStore::apply_to_library` (mutating progress fields only, never `book.id` or slice length/order). `index_by_id` is `#[serde(skip)]`, rebuilt on `load_metadata_with_outcome`, and maintained across `add`, `remove`, and `clear_all_data`.

2. **Removing an Actively Open Book (`src/app/actions.rs`) — Confirmed & Fixed**
   - **Root Cause:** `remove_books_domain` removed the book from `Library`, `ProgressStore`, `selection`, and deleted its covers on disk, but left `self.reader` open on the deleted book and `self.active_view` on `MainView::Details(deleted_id)`.
   - **Fix:** `remove_books_domain` now calls `self.cleanup_current_reader()` if `self.reader` is open on any removed book ID, and clears `self.selected_book_id` / returns `MainView::Details` to `MainView::AllManga` if the inspected book is removed.

3. **Uncancelled Background Cover Generation on Rapid `set_thumbnail_size` (`src/app/import.rs`, `src/app/state.rs`, `src/app/persistence.rs`, `src/library.rs`) — Confirmed & Fixed**
   - **Root Cause:** Rapidly switching thumbnail sizes spawned overlapping `ensure_covers_for_jobs` tasks with no cancellation token, wasting CPU/disk I/O and continuing after `clear_thumbnail_cache`, `clear_all_data`, or `request_quit`.
   - **Fix:** Added `ensure_covers_for_jobs_cancellable(..., cancel: Option<&AtomicBool>)` in `src/library.rs` and `cover_gen_cancel: Option<Arc<AtomicBool>>` on `Yomu`. `set_thumbnail_size`, `clear_thumbnail_cache`, `clear_all_data`, and `request_quit` now cancel any in-flight cover-generation task via `AtomicBool`.

4. **Archive Pool Deduplication & Handle Retention on Entry Errors (`src/archive.rs`) — Confirmed & Fixed**
   - **Root Cause:**
     - `checkin_archive` always pushed a new `CachedArchive` entry, allowing concurrent cache misses on the same `path` to insert duplicate handles and prematurely evict other archives.
     - `read_zip_page` and `probe_page_dimensions` only called `checkin_archive` when `res.is_ok()`, discarding a valid `ZipArchive` handle if a single entry was missing, oversized, or unprobeable.
     - `rar_worker_loop` broke out of the encrypted-entry branch without calling `header.skip()`, dropping `proc` instead of keeping the RAR worker handle open.
   - **Fix:** `checkin_archive` now updates an existing entry for the same `path` in-place; `read_zip_page` and `probe_page_dimensions` always return valid `ZipArchive` handles to the pool; `rar_worker_loop` skips encrypted entries to preserve the worker handle.

5. **PageCache Admission Priority Ordering (`src/pagecache.rs`) — Confirmed & Fixed**
   - **Root Cause:** `DecodeAdmissionController::try_admit_prefetch` reserved `active_bytes` *before* `active_total_count`, whereas `try_admit_active` reserved `active_total_count` *before* `active_bytes`, creating a priority-inversion window under concurrent oversized active admission.
   - **Fix:** Reordered `try_admit_prefetch` to acquire `active_total_count` before `active_bytes`, matching `try_admit_active`.

---

## 2. Concurrency & Lifecycle Guarantees Established

- **Active Reader vs. Library Removal:** Removing a book immediately cancels its background decode/probe tokens and releases its `Reader` and GPU textures (`garbage`), preventing dangling reads or stale progress writes.
- **Thumbnail Cover Generation:** Only one `set_thumbnail_size` cover-generation task is active at a time; superseded tasks and shutdown-interrupted tasks exit cooperatively at the next job boundary.
- **Archive Pool:** At most one pooled `ZipArchive` per canonical path; single-entry errors no longer leak/discard valid archive handles; RAR worker handles survive encrypted-entry errors.
- **Long-Session Stability:** Existing `archive_pool_high_concurrency_stress` and `test_sustained_long_reading_session_stability` plus the new 10-cycle open/close reader stress test confirm bounded `ARCHIVE_POOL` size, clean `garbage` draining, and zero leaked `Reader` state.

---

## 3. Files Modified & Regression Tests Added

- **Files Modified:** `src/library.rs`, `src/archive.rs`, `src/pagecache.rs`, `src/app/state.rs`, `src/app/actions.rs`, `src/app/import.rs`, `src/app/persistence.rs`, `src/tests.rs`.
- **Tests Added:**
  - `library::tests::ensure_covers_for_jobs_cancellable_stops_when_cancelled`
  - `tests::test_phase5_remove_open_book_thumbnail_cancel_and_reader_cycle_stability` (open-book removal cleanup, rapid `set_thumbnail_size` token cancellation, and 10-cycle reader open/close stability)

---

## 4. Validation Results (`devenv shell`)

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **484 active tests passed**, 0 failed (lib: 209 passed, 2 ignored; bin: 275 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly (`42.83s`) |

*(Includes `archive::tests::archive_pool_high_concurrency_stress` and `tests::test_sustained_long_reading_session_stability` passing inside `cargo test --all-targets`.)*

---

## 5. Remaining Risks & Limitations

- **Live Wayland Validation:** **Not performed** in this headless CLI environment (**UNVERIFIED**).
- **RAR `probe_page_dimensions`:** Still reads the full RAR entry in memory when probing a single RAR page due to `unrar` API constraints.
