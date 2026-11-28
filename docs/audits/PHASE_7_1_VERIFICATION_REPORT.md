# Phase 7.1 Verification & Hardening Report

**Date:** 2026-11-27  
**Scope:** Independent code verification of Phase 7 reliability, persistence, backup fallback, import cancellation cleanup, and background save error reporting.

---

## 1. Independently Verified Phase 7 Safeguards

- **Atomic Temp-File Replacement (`Library::write_bytes_atomically`):** Same-directory temp files (`<prefix>.tmp.<pid>.<nanos>.<counter>`), `f.sync_all()`, bounded Windows-retry `atomic_replace`, and Unix parent-directory sync are intact.
- **Unsupported Schema Protection:** `Library::load_metadata_with_outcome` returns `LibraryLoadOutcome::UnsupportedVersion` for `version > LIBRARY_VERSION` without modifying or downgrading `library.json`.
- **Empty vs. Missing File Distinction:** Missing `library.json` returns `Missing`, while an existing 0-byte `library.json` returns `CorruptedRecovered` and is backed up rather than treated as missing.
- **Transient Read/Permission Errors:** `IoError` is returned distinctly and leaves `verified_on_disk == false`.

---

## 2. Confirmed Weaknesses Discovered

1. **Unverified `fs::copy` + `fs::remove_file` Fallback & Unchecked `ProgressStore::save` Backup (`src/library.rs`, `src/progress.rs`):**
   - If `fs::rename` failed and fallback `fs::copy` produced an incomplete copy or `fs::remove_file` failed, a partial/duplicate `.corrupt` file could remain, and `ProgressStore::save` previously ignored `fs::rename` errors (`let _ = ...`) before overwriting.
2. **Unverified Non-Empty `Library::save` Bypass (`src/library.rs`):**
   - `Library::save` previously only refused to overwrite a non-empty on-disk `library.json` when `self.books.is_empty()`. If an unverified session (e.g., after `IoError`) imported 1 book, `Library::save` could overwrite the larger on-disk `library.json`.
3. **Mid-`build_book` Cancellation Orphaned Covers (`src/library.rs`):**
   - If `cancel` was set after `build_book` wrote JPEG cover thumbnails (`cover_written == true`) but before `build_book` returned, `build_book` bailed without calling `dirs.remove_book_covers(&id)`.
4. **Repeated Save-Error Toast Spam (`src/app/persistence.rs`, `src/app/state.rs`):**
   - Repeated debounced saves failing on disk-full/read-only errors would emit a new toast on every flush.

---

## 3. Exact Fixes Implemented

- **Verified Corrupt Backup Helper (`src/progress.rs`):** Added `backup_corrupt_file` / `backup_corrupt_file_with` that tries `fs::rename`, falls back to `fs::copy` only with exact byte-length verification (`copied == expected_len`), cleans up any partial backup on copy/length failure or source-removal failure, and returns `Err` so `CorruptedBackupFailed` / `save` never proceeds over an unbacked corrupt file. Wired into `Library::load_metadata_with_outcome`, `Library::save`, `ProgressStore::load_with_outcome`, and `ProgressStore::save`.
- **Strict Unverified Save Guard (`src/library.rs`):** Updated `Library::save` to refuse overwriting any non-empty on-disk `library.json` (`!existing_lib.books.is_empty()`) whenever `!self.verified_on_disk`, regardless of whether `self.books` is empty.
- **Mid-`build_book` Cover Cleanup (`src/library.rs`):** Added `if cover_written { dirs.remove_book_covers(&id); }` before `bail!("import cancelled")` in `build_book`.
- **Toast Deduplication (`src/app/state.rs`, `src/app/persistence.rs`):** Added `save_error_notified: bool` on `Yomu` (armed on first failure toast when `!is_quitting`, cleared on next successful save).

---

## 4. New Regression Tests & Their Purpose

Added 4 deterministic tests:
1. `progress::tests::backup_corrupt_file_with_rejects_partial_copy_and_preserves_original` (`src/progress.rs`) — Verifies incomplete fallback copies are cleaned up and the original file is preserved.
2. `progress::tests::backup_corrupt_file_with_failed_remove_cleans_up_backup_and_preserves_original` (`src/progress.rs`) — Verifies failed source deletion cleans up the duplicate backup and preserves the original file.
3. `library::tests::unverified_non_empty_library_refuses_to_overwrite_non_empty_library` (`src/library.rs`) — Verifies an unverified `Library` with newly added books cannot overwrite an existing non-empty `library.json`.
4. `library::tests::repeated_saves_after_corrupt_recovery_preserve_backup` (`src/library.rs`) — Verifies repeated `save()` calls after corruption recovery succeed while preserving the `.corrupt` backup.

---

## 5. Full Validation Results

Executed inside `devenv shell`:
- `cargo fmt --all -- --check` — **exit code 0**
- `cargo check --all-targets` — **exit code 0**
- `cargo check --bin yomu --features x11` — **exit code 0**
- `cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `cargo test --all-targets` — **exit code 0**
  - `src/lib.rs` (`--lib`): **197 passed, 0 failed, 2 ignored**
  - `src/main.rs` (`--bin yomu`): **258 passed, 0 failed, 16 ignored**
  - **Total:** **455 active tests passing**, 0 failed, 18 ignored benchmarks.
- `cargo build --release --bin yomu` — **exit code 0**

---

## 6. Remaining Limitations & Unverified Scenarios

- Hardware power loss mid-`fsync` / mid-`rename` cannot be reproduced in automated tests.
- External modification of `library.json` by a second concurrent Yomu process is not locked across processes (Yomu assumes single-instance data-dir ownership).
- Interactive Wayland visual verification of error toasts remains **UNVERIFIED**.
