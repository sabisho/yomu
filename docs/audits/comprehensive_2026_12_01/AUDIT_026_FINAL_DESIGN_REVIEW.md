# `AUDIT-026` — Final Concurrency Design Verification

**Date:** 2026-12-01  
**Mode:** Strictly read-only design verification (no source, test, or dependency modifications).

---

## 1. Verified Execution Model

Inspecting `src/app/state.rs`, `src/app/actions.rs`, `src/app/import.rs`, and `src/library.rs` establishes the current control and data flow:

1. **Book IDs:** `library::book_id(&path)` (`src/library.rs:2264, 2569`) computes a deterministic ID from the canonical/source path, so removing and re-importing the same path produces the same `id`.
2. **Deletion path (`remove_book` / `remove_books`):**
   - `remove_books_domain` (`src/app/actions.rs:821-863`) mutates UI state (`library.remove_batch`, `progress.remove_batch`, `invalidate_cover_cache_size`).
   - `remove_covers_background` (`src/app/actions.rs:886-901`) allocates `delete_seq = self.cover_op_seq.fetch_add(1, Ordering::AcqRel) + 1` on the UI thread and spawns `remove_covers_with_epoch_guard` (`:865-884`) on `cx.background_executor()`, which locks `cover_import_epochs`, skips `id` if `epochs.get(id) > Some(&delete_seq)`, and otherwise calls `DataDirs::remove_book_covers(id)` (`src/library.rs:156-164`, unlinking `Small`, `Medium`, `Large`, and legacy `<id>.jpg`).
3. **Import path (`import_paths`):**
   - `import_paths` (`src/app/import.rs:217-258`) guards `if self.importing` (`:221`), allocates `import_seq = self.cover_op_seq.fetch_add(1, Ordering::AcqRel) + 1` on the UI thread (`:234`), and spawns `library::import_paths_with_progress_cancellable` (`src/library.rs:2221-2364`).
   - Inside `build_book` (`src/library.rs:2559-2617`), covers for `Medium`, `Small`, and `Large` are written atomically (`write_cache_bytes_atomically` / `hard_link`) **without** holding `cover_import_epochs`.
   - `build_book` checks `is_cancelled(cancel)` before `Medium` (`:2593`) and after the loop (`:2618`), **not** between `Medium`, `Small`, and `Large` writes.
   - Only **after** `build_book` succeeds does `on_book` (`src/library.rs:2287, 2343`) invoke `record_reimported_cover_epoch` (`src/app/import.rs:410-430`), which locks `cover_import_epochs`, runs `epochs.insert(book.id.clone(), import_seq)`, and calls `library::ensure_covers_for_jobs` for `thumb_size` only.

---

## 2. Proven Races & Exact Interleavings

1. **Case C (Registration-order race — proven partial cover loss):**
   - `remove` allocates `delete_seq = 1` -> `import` (`import_seq = 2`) runs `build_book` writing `Medium`, `Small`, `Large` -> `remove_covers_with_epoch_guard(1)` acquires `cover_import_epochs`, sees `epochs.get(id) == None`, and unlinks all 3 sizes -> `record_reimported_cover_epoch` registers `2` and calls `ensure_covers_for_jobs` only for `thumb_size`, leaving the other 2 sizes missing.
2. **Opposing-sequence interleaving (Import `seq=2`, then Removal `seq=3` — proven orphan/split covers):**
   - Import (`import_seq = 2`) starts `build_book` (or registers `2` before `build_book`) and writes `Medium` (`src/library.rs:2599`).
   - Removal (`delete_seq = 3`) runs `remove_covers_with_epoch_guard(3)`: `2 <= 3`, so `remove_book_covers` unlinks `Medium`/`Small`/`Large`.
   - `build_book` is not holding `cover_import_epochs` and does not check cancellation between sizes, so it proceeds to write `Small` (`:2605-2606`) and `Large` (`:2611-2612`).
   - **Result:** Individual files are not torn/corrupted (writes are atomic temp-file renames), but **covers reappear after removal** and the 3-size cover set is split/inconsistent (`Small`/`Large` present, `Medium` deleted). `import_cancel` is not triggered by `remove_books`, and `BoundedCoverCache` size/state is out of sync with disk.
3. **Case D (`clear_all_data` + overlapping import — proven epoch downgrade):**
   - `clear_all_data` (`src/app/import.rs:127-130`) sets `import_cancel` to `true` and resets `self.importing = false` immediately on the UI thread while Import 1's background thread may have just passed `if is_cancelled(cancel)` (`src/library.rs:2283` or `:2339`) and entered `on_book` -> `record_reimported_cover_epoch(..., import_seq = 1)`.
   - Import 2 (`import_seq = 2`) starts on the UI thread and registers `epochs[id] = 2`.
   - Import 1's `epochs.insert(book.id.clone(), 1)` (`src/app/import.rs:420`) unconditionally overwrites `2` with `1`. (UI state stays safe because `ImportEvent::Book` checks `!is_active || cancelled` at `import.rs:325`, but the epoch map is downgraded.)

---

## 3. Recommended Synchronization Design

Use a **per-book lock + monotonic sequence guard** (`CoverCoordinator`, zero new dependencies, zero UI-thread blocking):

- **Data structure:**
  - `op_seq: AtomicU64` — incremented wait-free (`fetch_add(1, AcqRel) + 1`) on the UI thread for every `import_paths`, `remove_covers_background`, `set_thumbnail_size`, `clear_thumbnail_cache`, and `clear_all_data`.
  - `in_flight: AtomicUsize` — incremented on UI thread before spawning cover-mutating background work; decremented via an RAII guard when the background task finishes.
  - `books: Mutex<HashMap<String, Arc<Mutex<u64>>>>` — maps `book_id` -> per-book `Arc<Mutex<latest_seq>>`. The outer `books` mutex is held **only** for nanosecond map lookup/insert (`Arc::clone`), never during filesystem I/O.
- **Per-book execution protocol (background threads only):**
  - **Cover write (`build_book` cover step / `ensure_covers_for_jobs`):**
    1. Acquire per-book `Arc<Mutex<u64>>`.
    2. Re-check `is_cancelled(cancel)` and check `if *latest_seq > import_seq { return; }` (a newer deletion or newer import already won — do not write stale/orphan covers).
    3. Set `*latest_seq = import_seq` and write `Medium`/`Small`/`Large` covers **while holding that book's per-book mutex**.
  - **Cover deletion (`remove_covers_background`):**
    1. For each `id`, acquire that book's per-book `Arc<Mutex<u64>>`.
    2. Check `if *latest_seq > delete_seq { continue; }` (a newer import already won — skip deletion).
    3. Set `*latest_seq = delete_seq` and call `dirs.remove_book_covers(id)` **while holding that book's per-book mutex**.

**Evaluation:**
- Independent book IDs (`A` vs `B`) acquire different `Arc<Mutex<u64>>` instances and execute fully concurrently.
- Same-book writes and deletes are mutually exclusive across all 3 thumbnail sizes, eliminating Case C, the Import(2)/Removal(3) split-cover race, and Case D epoch downgrades.
- UI thread remains completely lock-free.

---

## 4. Why Simpler Alternatives Are Insufficient

- **Registering epoch before `build_book` without a per-book lock:** Fixes Case C against `delete_seq < import_seq`, but **fails** when `delete_seq > import_seq` runs concurrently with `build_book`, allowing covers to reappear after removal and splitting the 3 thumbnail sizes.
- **Epoch check before each cover write without a per-book lock:** Leaves a TOCTOU window between the epoch check and the atomic rename/unlink, so `build_book` can still write a cover after `remove_book_covers` ran.
- **Global serialized cover queue / global mutex:** Correct for ordering, but unnecessarily serializes unrelated books' archive extraction and JPEG encoding behind each other.

---

## 5. Safe Epoch / Lifecycle Cleanup Strategy

- **Why naive `books.clear()` in `clear_all_data` is unsafe:** If an in-flight task still holds or looks up an old `Arc<Mutex<u64>>` for `id` while a post-reset task creates a new `Arc<Mutex<u64>>` for the same `id`, mutual exclusion between the two tasks is broken.
- **Practical growth:** `books` has at most 1 entry per distinct `book_id` touched in the session (typically a few KB to ~1–2 MB for 10,000 books).
- **Safe cleanup rule:** Only prune `books` (e.g., `books.retain(|_, v| *v.lock()...)` or `books.clear()`) when `in_flight.load(Ordering::Acquire) == 0` (verified via RAII drop guards on every spawned cover-mutating task). When `in_flight == 0`, no task with an older `seq` exists anywhere, so clearing the map is race-free.

---

## 6. Deterministic Regression Test Plan

1. **Deletion between import registration and cover write (Case C):** Inject/trigger `remove_covers_background(delete_seq=1)` after `import_seq=2` is allocated but before `build_book` writes, and assert `Small`, `Medium`, and `Large` covers all survive.
2. **Deletion during multi-size cover generation (Section 2 interleaving):** Allocate `import_seq=2`, then `delete_seq=3`; hold/synchronize `build_book` mid-write vs `remove_covers_with_coordinator(3)` and assert either all 3 sizes are absent (if `3` ran after `2`) or `2` is skipped cleanly (if `3` ran first) — never partial/reappearing covers.
3. **Opposing sequence order (`import=2`, `delete=1` and `import=1`, `delete=2`):** Verify newer sequence always wins on disk using real `CoverCoordinator` + `build_book`/`ensure_covers_for_jobs` + `remove_book_covers`.
4. **Two overlapping imports of the same ID (`seq=1` and `seq=2`):** Complete `seq=2` first, then run `seq=1`, then run `delete_seq=1.5` (i.e., `import_1=1`, `delete=2`, `import_2=3`): verify `import_1` cannot downgrade `latest_seq=3` and `delete=2` cannot remove `import_2`'s covers.
5. **`clear_all_data` with pending `on_book` callback:** Verify `in_flight > 0` prevents unsafe map clearing and `seq=1` cannot corrupt `seq=3` after reset.
6. **Independent book IDs:** Verify holding per-book lock for `book_a` does not block cover write/delete for `book_b`.

---

## 7. Recommended Implementation Sequence (Future Hardening Step)

1. Add `CoverCoordinator` (`op_seq`, `in_flight`, `books: Mutex<HashMap<String, Arc<Mutex<u64>>>>`) in `src/library.rs` (or `src/app/state.rs` + tiny trait/callback in `src/library.rs`).
2. Route `build_book`'s cover-write block (`src/library.rs:2593-2616`), `ensure_covers_for_jobs_cancellable`, and `remove_covers_background` (`src/app/actions.rs`) through `CoverCoordinator`.
3. Attach RAII `in_flight` guard to `import_paths`, `remove_covers_background`, `set_thumbnail_size`, `clear_thumbnail_cache`, and `clear_all_data`, pruning `books` only when `in_flight == 0`.
4. Replace the synchronous `test_audit_026_*` test with the deterministic multi-case suite in Section 6 and run the full `devenv shell` validation matrix.
