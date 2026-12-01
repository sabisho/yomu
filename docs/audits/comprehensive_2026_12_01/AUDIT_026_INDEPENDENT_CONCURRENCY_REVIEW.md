# Independent Concurrency Review — `AUDIT-026` Cover Deletion / Reimport

**Date:** 2026-12-01  
**Mode:** Strictly read-only concurrency verification (no source/test/config modifications).

---

## 1. Executive Verdict

**Verdict:** **`PARTIALLY SAFE`**

The `cover_op_seq` + `cover_import_epochs` mechanism prevents permanent loss of the **active `thumb_size` cover** in both delayed-deletion and registration-order races, and introduces zero UI-thread blocking. However, it has **two proven correctness gaps** and **one regression-test gap**:
1. **Case C (Registration-order race):** `build_book` writes all 3 thumbnail sizes (`Medium`, `Small`, `Large`) *before* `record_reimported_cover_epoch` registers `import_seq`. A delayed `remove_covers_background` executing in that window deletes all 3 sizes, and `record_reimported_cover_epoch` only regenerates `thumb_size`, leaving the other two sizes missing.
2. **Case D (Overlapping import after `clear_all_data`):** `epochs.insert(book.id.clone(), import_seq)` unconditionally overwrites existing epochs instead of keeping `max`, allowing a late callback with a smaller `import_seq` to downgrade a newer import's epoch.
3. **Regression Test Scope:** `test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover` only tests post-registration synchronous ordering (`record_reimported_cover_epoch` called before `remove_covers_with_epoch_guard`), not Case C or real async `remove_books` + `import_paths` tasks.

---

## 2. Actual Execution Order & References

- **Removal & Cover Deletion Scheduling:**
  - `Yomu::remove_book` / `Yomu::remove_books` (`src/app/actions.rs`) call `remove_books_domain(ids)` (updates `library`, `progress`, `selection`, `invalidate_cover_cache_size()`) and then `remove_covers_background(ids, cx)` (`src/app/actions.rs:886-901`).
  - On the UI thread, `remove_covers_background` allocates `delete_seq = self.cover_op_seq.fetch_add(1, Ordering::AcqRel) + 1` (`:890-893`) and spawns `Yomu::remove_covers_with_epoch_guard(&dirs, &ids, delete_seq, &cover_import_epochs)` (`:865-884`) on `cx.background_executor()`.
  - `remove_covers_with_epoch_guard` locks `cover_import_epochs`, skips `id` if `epochs.get(id).copied().is_some_and(|import_seq| import_seq > delete_seq)`, and otherwise calls `DataDirs::remove_book_covers(id)` (`src/library.rs:156-164`, unlinking `Small`, `Medium`, `Large`, and legacy `<id>.jpg`).
- **Import Scheduling & Cover Writing:**
  - `Yomu::import_paths` (`src/app/import.rs:217-258`) rejects concurrent UI imports when `self.importing == true` (`:221-224`), captures `thumb_size` (`:233`), allocates `import_seq = self.cover_op_seq.fetch_add(1, Ordering::AcqRel) + 1` on the UI thread (`:234`), and spawns `library::import_paths_with_progress_cancellable` (`src/library.rs:2221-2350`) on `cx.background_executor()`.
  - Inside `import_paths_with_progress_cancellable`, `book_id(&path)` (`src/library.rs:2264`) computes the deterministic FNV-1a ID, and `build_book` (`src/library.rs:2559-2617`) extracts and writes covers for `Medium`, `Small`, and `Large` (`:2596-2613`).
  - **After** `build_book` returns `Ok(book)`, the `on_book` closure (`src/app/import.rs:245-254`) calls `Yomu::record_reimported_cover_epoch(&cover_import_epochs, &dirs, book, import_seq, thumb_size)` (`src/app/import.rs:410-430`), which locks `cover_import_epochs`, inserts `(book.id, import_seq)`, and calls `library::ensure_covers_for_jobs(&[job], dirs, thumb_size)` (`src/library.rs:2088-2128`).
- **Other Cover-Mutation Paths:**
  - `set_thumbnail_size` (`src/app/import.rs:22-64`) and `clear_thumbnail_cache` (`:76-108`) use `cover_gen_cancel` without `cover_import_epochs`; `clear_all_data` (`:120-181`) cancels `import_cancel` + `cover_gen_cancel`, resets `self.importing = false` (`:130`), and spawns `dirs.clear_covers()`.

---

## 3. Concurrency Interleaving Matrix

| Case | Interleaving | Outcome in Current Implementation |
|---|---|---|
| **A — Delayed deletion** | `remove` (`delete_seq=1`) -> `import` (`import_seq=2`) writes covers & registers `epochs[id]=2` -> `remove_covers_with_epoch_guard(1)` runs | **Safe.** `2 > 1`, so deletion skips `id`. All cover sizes preserved. |
| **B — Import before deletion** | `import` (`import_seq=1`) registers `epochs[id]=1` -> `remove` (`delete_seq=2`) -> `remove_covers_with_epoch_guard(2)` runs | **Safe.** `1 > 2` is false, so deletion removes `id`'s covers as intended. |
| **C — Registration-order race** | `remove` (`delete_seq=1`) -> `import` (`import_seq=2`) runs `build_book` (writes `Small`/`Medium`/`Large`) -> `remove_covers_with_epoch_guard(1)` runs **before** `record_reimported_cover_epoch` -> `record_reimported_cover_epoch` runs | **Partial Loss.** `remove_covers_with_epoch_guard` sees `epochs[id] == None` and deletes all 3 sizes; `record_reimported_cover_epoch` then restores only `thumb_size` (`ensure_covers_for_jobs`), leaving the other 2 sizes deleted. |
| **D — Overlapping imports** | Normally blocked by `if self.importing` (`import.rs:221`), **except** `clear_all_data` resets `self.importing = false` (`import.rs:130`) while Import 1 (`seq=1`) is mid-`on_book`. Import 2 (`seq=3`) registers `3`, then Import 1 overwrites `epochs[id]=1`. | **Epoch Downgrade.** Unconditional `epochs.insert` can overwrite a higher `import_seq` with a lower one (though Import 1 checks `is_cancelled` before `on_book` on `work.len() < 4` and `rx` loop). |
| **E — Multiple removals** | `remove` (`seq=1`), `import` (`seq=2`), `remove` (`seq=3`) | **Safe** once `epochs[id]=2` is registered: `seq=1` skips, `seq=3` deletes. |
| **F — Import failure / cancellation** | `build_book` fails before `on_book` (`epochs` untouched); or cancelled after `build_book` (`dirs.remove_book_covers` cleans up, `on_book` skipped). | **Safe.** Failed/cancelled imports never register a stale epoch. |
| **G — Long-running sessions** | Repeated import/remove cycles over time | **Unbounded growth (per distinct ID).** Entries are never removed from `cover_import_epochs` on `remove_covers_with_epoch_guard` or `clear_all_data`. |

---

## 4. Synchronization, Ownership & Lifetime Review

- **UI-thread blocking:** None. `cover_op_seq.fetch_add(1, Ordering::AcqRel)` is lock-free; `cover_import_epochs` is only locked on `cx.background_executor()`.
- **Mutex & filesystem coordination:** `cover_import_epochs` protects both the epoch map and the filesystem unlink (`remove_covers_with_epoch_guard`) / `ensure_covers_for_jobs` check, **except** `build_book` writes outside that mutex (causing Case C).
- **Detached background tasks & shutdown:** Detached tasks clone `Arc<DataDirs>` and `Arc<Mutex<HashMap<String, u64>>>`; they do not borrow `Yomu` or `TestAppContext` after drop.
- **Cache invalidation:** `remove_books_domain` calls `self.invalidate_cover_cache_size()`. If deletion is skipped because the book was re-imported, `BoundedCoverCache` entries for the same `cover_path` remain valid.

---

## 5. Regression Test Assessment (`src/app/actions.rs:1646-1745`)

`test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover` verifies:
- Epoch comparison (`import_seq > delete_seq` skips deletion; `delete_seq_after > import_seq` deletes),
- Real `DataDirs::remove_book_covers` behavior for non-reimported `b2`.

It **does not** prove safety against Case C because it manually writes `"new-reimported-cover"` and calls `record_reimported_cover_epoch` **before** `remove_covers_with_epoch_guard`, rather than interleaving deletion between `build_book` and `record_reimported_cover_epoch` or exercising real `remove_books` + `import_paths` tasks.

---

## 6. Smallest Technically Sound Correction (Recommended, Not Implemented Here)

1. **Register epoch before `build_book` writes covers (fixes Case C):** Pass an epoch-registration hook (or register `(id, import_seq)` under `cover_import_epochs` right after `let id = book_id(path)` / before `build_book` writes cover files in `import_paths_with_progress_cancellable`), or make `record_reimported_cover_epoch` ensure all sizes / invoke `register` prior to `build_book`.
2. **Monotonic epoch update (fixes Case D):** In `record_reimported_cover_epoch`:
   ```rust
   epochs
       .entry(book.id.clone())
       .and_modify(|e| *e = (*e).max(import_seq))
       .or_insert(import_seq);
   ```
3. **Epoch map pruning (addresses Case G):** Clear `cover_import_epochs` in `clear_all_data` (on background executor under the mutex). (Pruning individual IDs in `remove_covers_with_epoch_guard` is only safe if no older `delete_seq` is still in flight; tracking an active minimum in-flight `delete_seq` or keeping per-session distinct IDs bounded is the safe alternative.)
4. **Additional deterministic tests to add:**
   - **Case C test:** Run `build_book` (creating `Small`, `Medium`, `Large`), run `remove_covers_with_epoch_guard(delete_seq)` *before* `record_reimported_cover_epoch(import_seq)`, and assert all expected cover sizes survive.
   - **Case D test:** Call `record_reimported_cover_epoch(..., seq=3)` then `record_reimported_cover_epoch(..., seq=1)` and assert `remove_covers_with_epoch_guard(..., delete_seq=2)` still preserves the cover.
