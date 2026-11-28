# Phase 7 — Reliability, Persistence & Recovery Audit

**Date:** 2026-11-27  
**Scope:** Persistence atomicity, corruption/version recovery, import transactionality, background task lifecycle, filesystem error handling, and user-visible error reporting across `src/library.rs`, `src/progress.rs`, `src/archive.rs`, `src/app/state.rs`, `src/app/persistence.rs`, and `src/app/import.rs`.

---

## 1. Audited Subsystems & Source Files

- **Library Persistence & Import Discovery:** [`src/library.rs`](../../src/library.rs)
- **Progress Sidecar Persistence:** [`src/progress.rs`](../../src/progress.rs)
- **Archive & CBR Session Handling:** [`src/archive.rs`](../../src/archive.rs)
- **Startup Recovery & Root State:** [`src/app/state.rs`](../../src/app/state.rs)
- **Async Autosave & Graceful Shutdown:** [`src/app/persistence.rs`](../../src/app/persistence.rs)
- **Import Orchestration & Cache Reset:** [`src/app/import.rs`](../../src/app/import.rs)

---

## 2. Existing Protections Already Verified Correct

- **Atomic File Writes (`Library::write_bytes_atomically`):** Writes to same-directory unique temp files (`<prefix>.tmp.<pid>.<nanos>.<counter>`), calls `f.sync_all()`, performs bounded Windows-retry `atomic_replace`, and syncs the parent directory on Unix.
- **Progress Sidecar Recovery (`ProgressStore`):** Uses `ProgressLoadOutcome` (`Loaded`, `Missing`, `CorruptedRecovered`, `CorruptedBackupFailed`, `IoError`), `verified_on_disk: AtomicBool` guard in `save()`, `fs::copy` fallback on rename failure, and safe non-clobbering `.corrupt.<ts>` backups.
- **Archive Path & Decompression Safety (`src/archive.rs`):** Enforces `is_safe_archive_entry_name`, symlink containment (`resolve_safe_folder_entry`), `MAX_PAGE_BYTES` streaming/UnRAR bounded callbacks, `ARCHIVE_POOL` `(len, mtime)` validation, and `RarSession` RAII cleanup.
- **4-Tier Graceful Shutdown (`src/app/persistence.rs`):** Flushes pending library & progress saves on background executor, blocks new mutations via `is_quitting`, and shows `ForceQuit` recovery dialog if final save fails.

---

## 3. Concrete Reliability Weaknesses

### W1 — Critical: `Library` Lacks `verified_on_disk` Guard, `LibraryLoadOutcome`, and Unsupported Schema Protection
- **Location:** `src/library.rs:951-990, 1090-1095`, `src/app/state.rs:239-242`
- **Evidence:**
  1. `Library::load_metadata` returns `Result<Library>`. On `Err` (e.g., `PermissionDenied`, `CorruptedBackupFailed`, or transient I/O error), `Yomu::with_dirs` falls back to `Library::default()`. Any subsequent `Library::save` (e.g., changing settings or importing) overwrites the original `library.json` on disk.
  2. `Library::load_metadata` lacks `fs::copy` + `fs::remove_file` fallback when `fs::rename` fails on corrupt backup.
  3. `Library::migrate` unconditionally sets `self.version = LIBRARY_VERSION` even if `self.version > LIBRARY_VERSION` (an unsupported future schema version), risking silent downgrade/data loss.
- **Impact:** Permanent loss of user library metadata and favorites on transient read failure, failed corrupt backup, or opening a newer-version `library.json`.

### W2 — High: Cancelled Import Can Leave Orphaned Cover Files
- **Location:** `src/library.rs:1468-1474`
- **Evidence:** `import_paths_with_progress_cancellable` calls `build_book(...)`, which writes JPEG cover thumbnails (`covers/<id>.jpg`). If `is_cancelled(cancel)` becomes `true` immediately after `build_book` returns `Ok(book)`, the function returns `report` without calling `dirs.remove_covers(&book.id)`.
- **Impact:** Orphaned cover files accumulate on disk for books never added to the library.

### W3 — High: Background Save Failures Outside Shutdown Are Not Surfaced to the User
- **Location:** `src/app/persistence.rs:162-164, 236-238`
- **Evidence:** `flush_progress_background` and `flush_save_background` log `eprintln!("yomu: failed to save ...")` on error and never notify the UI via `show_toast`.
- **Impact:** Disk-full or read-only directory errors during active reading/editing fail silently from the user's perspective.

### W4 — Medium: Startup Progress Migration Save Error Silently Ignored
- **Location:** `src/app/state.rs:250-252`
- **Evidence:** `if store.harvest_from_library(&library) > 0 { let _ = store.save(&dirs); }` discards any save error during v3 -> progress-sidecar migration.

---

## 4. Recommended Fixes (Ordered by Impact)

1. **[Priority 1 & 2]** Introduce `LibraryLoadOutcome` (`Loaded`, `Missing`, `CorruptedRecovered`, `CorruptedBackupFailed`, `UnsupportedVersion`, `IoError`) and `verified_on_disk` guard on `Library` (`src/library.rs`, `src/app/state.rs`), including `fs::copy` backup fallback and refusing to overwrite an unverified readable/future-version `library.json`.
2. **[Priority 3]** Clean up cover files (`dirs.remove_covers(&book.id)`) if import is cancelled right after `build_book` (`src/library.rs`).
3. **[Priority 5]** Surface background `library.save` / `progress.save` failures to the user via `show_toast` (rate-limited/transition-based to avoid toast spam) (`src/app/persistence.rs`), and surface startup migration `store.save` errors (`src/app/state.rs`).

---

## 5. Scenarios That Cannot Be Fully Verified in Automated Tests

- Real hardware power-loss / kernel crash mid-`rename` or mid-`fsync`.
- Physical cross-filesystem / network-mounted (NFS/SMB) lock semantics.
- Physical Windows antivirus sharing violations (tested deterministically via `atomic_replace_with_retry` injection).
