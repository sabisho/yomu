# `AUDIT-026` — `CoverCoordinator` Implementation Report

**Date:** 2026-12-01  
**Base HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Independent Review:** **APPROVED**

---

## 1. Coordinator Architecture

Implemented [`CoverCoordinator`](file:///home/sabisho/Projects/yomu/src/library.rs#L226-L280) in `src/library.rs` and stored `pub(crate) cover_coordinator: Arc<yomu::library::CoverCoordinator>` on `Yomu` ([state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs#L180)), replacing `cover_op_seq` and `cover_import_epochs`:

- **Wait-free UI-thread sequencing:** `next_seq(&self) -> u64` (`op_seq.fetch_add(1, Ordering::AcqRel) + 1`) and `record_global_clear(&self) -> u64` (`global_clear_seq.fetch_max(seq, Ordering::AcqRel)`). Zero UI-thread locking.
- **Strictly acyclic lock hierarchy:**
  1. `dir_rw: RwLock<()>` — `.read()` for per-book operations (independent books run concurrently); `.write()` solely for global `dirs.clear_covers()`.
  2. `books: Mutex<HashMap<String, Arc<Mutex<u64>>>>` — locked only long enough to `Arc::clone` / insert the per-book `Mutex<u64>`, then immediately dropped before any per-book lock or filesystem I/O.
  3. Per-book `Mutex<u64>` (`latest_seq`) — held across that book's filesystem mutation.
- **Lifecycle simplicity:** Per-book entries in `books` are retained for the session (bounded by distinct book IDs) so stale/concurrent operations never race against map entry removal.

---

## 2. Synchronized Cover Mutation Paths

- **Import multi-size cover generation (`build_book_coordinated`):** [library.rs](file:///home/sabisho/Projects/yomu/src/library.rs#L2732-L2818) decodes the cover JPEG off-lock, then calls `coord.run_book_op(&id, seq, ...)` wrapping `write_book_covers_from_jpeg` (`Medium`, `Small`, `Large`). Superseded imports abort cleanly (`Err("cover import superseded by newer operation")`); cancellation cleanup routes through `remove_covers_with_sync`.
- **Import pipeline (`import_paths`):** [import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs#L251-L265) allocates `import_seq = self.cover_coordinator.next_seq()` on the UI thread and runs `import_paths_with_progress_cancellable_coordinated`.
- **Background cover deletion (`remove_covers_background`):** [actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs#L865-L890) allocates `delete_seq = self.cover_coordinator.next_seq()` on the UI thread and calls `remove_covers_with_coordinator`, executing `dirs.remove_book_covers(id)` inside `coord.run_book_op(id, delete_seq, ...)`.
- **Thumbnail resize (`set_thumbnail_size`):** [import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs#L48-L62) allocates `size_seq` and runs `ensure_covers_for_jobs_cancellable_coordinated` ([library.rs](file:///home/sabisho/Projects/yomu/src/library.rs#L2164-L2227)).
- **Thumbnail cache clear (`clear_thumbnail_cache`):** [import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs#L109-L121) allocates `clear_seq = record_global_clear()`, wipes `covers_dir` inside `coordinator.run_global_clear`, and regenerates via `ensure_covers_for_jobs_cancellable_coordinated(..., Some((&coordinator, clear_seq)))`.
- **Reset all data (`clear_all_data`):** [import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs#L190-L195) advances `record_global_clear()` and wipes `covers_dir` inside `coordinator.run_global_clear`.

*(Note: `DataDirs::migrate_legacy_covers` runs only during `DataDirs::at` startup initialization, and `Library::remove` has no callers in `src/app/` or `src/main.rs`.)*

---

## 3. Operation Precedence, Clear-All & Cancellation Guarantees

- Inside `run_book_op`, `if seq < clear_seq || *latest > seq { return None; }` ensures:
  - Older deletions (`seq=1`) cannot remove newer imports (`seq=2`) regardless of lock acquisition order.
  - Older imports (`seq=1` or `seq=2`) cannot write orphan/split covers after a newer deletion (`seq=3`) or newer import (`seq=3`) has taken precedence, and can never downgrade `*latest`.
  - Pre-`clear_all_data` / pre-`clear_thumbnail_cache` operations (`seq < clear_seq`) are rejected, while `dir_rw.write()` drains any already-running per-book cover mutation before `dirs.clear_covers()` runs.
  - Same-sequence cancellation cleanup (`remove_covers_with_sync`) succeeds unless a newer operation (`seq2 > seq1`) has already claimed the book.

---

## 4. Regression Tests (9 Deterministic Tests — All Passing)

In [src/library.rs](file:///home/sabisho/Projects/yomu/src/library.rs#L5064-L5403) (all checking all 3 cover sizes `Small`, `Medium`, `Large`):
1. `cover_coordinator_older_delete_then_newer_import_preserves_all_sizes`
2. `cover_coordinator_newer_import_wins_when_locking_before_older_delete`
3. `cover_coordinator_older_import_followed_by_newer_delete_removes_all_sizes`
4. `cover_coordinator_deletion_during_multi_size_generation_never_leaves_split_covers` (uses `std::sync::Barrier`)
5. `cover_coordinator_overlapping_imports_never_downgrade_epoch`
6. `cover_coordinator_different_books_execute_concurrently` (uses `std::sync::Barrier` proving book `B` completes while book `A` holds its lock)
7. `cover_coordinator_cancelled_import_cleans_up_without_deleting_newer_import`
8. `cover_coordinator_repeated_import_removal_cycles_stay_consistent`

In [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs#L1636-L1729):
9. `test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover` (real coordinated import vs stale deletion + `clear_all_data` global clear barrier across all 3 cover sizes).

---

## 5. Validation Results & Independent Review

- **Independent Reviewer Verdict:** **APPROVED** (verified sequence allocation/precedence, per-book lock lifetime, all cover mutation paths, clear-all ordering, acyclic deadlock-free lock hierarchy, and all 9 regression tests).
- **Validation Matrix (`devenv shell`):**
  - `cargo fmt --all -- --check`: exit `0`
  - `cargo check --all-targets`: exit `0`
  - `cargo clippy --all-targets --all-features -- -D warnings`: exit `0`
  - `cargo test --all-targets`: exit `0` — **238 lib passed** (2 ignored, `8.23s`) + **328 bin passed** (18 ignored, `25.36s`) = **566 active tests passed** (0 failed, 20 ignored, **586 total**)
  - `cargo build --release`: exit `0` (`Finished release profile [optimized] target(s) in 2m 24s`)
- **Remaining Limitations:** `books` retains one `Arc<Mutex<u64>>` per distinct book ID touched in a session; `AUDIT-017` (`gpui-fast-wgpu` missing `rounded_clip_fixtures.rs`) remains an external vendored blocker.
