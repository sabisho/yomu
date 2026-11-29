# Phase 1 — Critical Correctness & Data Integrity Implementation Report

**Date:** 2026-11-29  
**Scope:** Phase 1 critical correctness, runtime panic, integer overflow, and persistence data-loss fixes.  
**Baseline:** `devenv shell cargo test --lib` passed with **199 passed, 0 failed, 2 ignored**.

---

## 1. Summary of Investigated Findings

| ID | Area | Finding | Status |
|---|---|---|---|
| A | `src/archive.rs` | UTF-8 character-boundary panic in `is_image_name` and `is_archive_name` | **Confirmed & Fixed** |
| B | `src/pagecache.rs` | Unchecked `current + ahead` integer overflow in `prefetch_order` | **Confirmed & Fixed** |
| C | `src/progress.rs` | Unverified `ProgressStore::save` can overwrite valid progress; missing `UnsupportedVersion` handling | **Confirmed & Fixed** |
| D | `src/library.rs` | `Library::load_metadata_with_outcome` classifies incompatible future schemas as corrupt | **Confirmed & Fixed** |
| E | `src/library.rs` | Non-atomic `fs::write` in both cover-generation paths (`ensure_covers_for_jobs`, `build_book`) | **Confirmed & Fixed** |

---

## 2. Detailed Findings, Root Causes & Fixes

### A. Archive Handling — `src/archive.rs`

- **Status:** Confirmed & Fixed
- **Root Cause:** `is_image_name` and `is_archive_name` sliced `&str` using `name[name.len() - ext.len()..]`. When `name` contained multi-byte UTF-8 characters such that `name.len() - ext.len()` landed inside a multi-byte character (e.g., `"aあbc"` with `ext = ".jpg"`), Rust panicked at runtime with `byte index is not a char boundary`.
- **Before:**
  ```rust
  name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
  ```
- **After:** Extracted `has_ascii_extension(name: &str, extensions: &[&str]) -> bool` comparing raw ASCII byte slices:
  ```rust
  let name_bytes = name.as_bytes();
  extensions.iter().any(|ext| {
      let ext_bytes = ext.as_bytes();
      name_bytes.len() >= ext_bytes.len()
          && name_bytes[name_bytes.len() - ext_bytes.len()..].eq_ignore_ascii_case(ext_bytes)
  })
  ```
- **Regression Test Added:** `archive::tests::extension_checks_handle_unicode_and_short_names` (empty strings, shorter-than-extension names, multi-byte UTF-8 boundary traps, Unicode immediately before extensions, mixed-case extensions).

---

### B. Page Cache — `src/pagecache.rs`

- **Status:** Confirmed & Fixed
- **Root Cause:** `prefetch_order(current, total)` computed `(1..=PREFETCH_AHEAD).map(|ahead| current + ahead)` with unchecked addition, then sorted and retained `< total`. When `current` was near `usize::MAX`, `current + ahead` panicked in debug mode or wrapped around to `0, 1, 2...` in release mode.
- **Before:** Unchecked `current + ahead`, followed by `sort_by_key` and `retain(|index| *index < total)`.
- **After:** Early return `Vec::new()` when `total == 0`, then iterate `distance in 1..=PREFETCH_AHEAD.max(PREFETCH_BEHIND)` using `current.checked_add(distance)` and `current.checked_sub(distance)` with `< total` filtering inline—eliminating both overflow and the `sort_by_key` pass while preserving the exact `(distance, *index < current)` ordering.
- **Regression Test Added:** `pagecache::tests::prefetch_order_handles_overflow_and_boundaries` (`total == 0`, `current == usize::MAX`, `usize::MAX - 1`, `usize::MAX - 2`, and `current >= total`).

---

### C. Progress Persistence — `src/progress.rs` (+ `src/library.rs`, `src/app/state.rs`)

- **Status:** Confirmed & Fixed
- **Root Cause:**
  1. `ProgressStore::save` only checked `if let Ok(existing) = fs::read_to_string(&file) && serde_json::from_str::<ProgressStore>(&existing).is_err()`. If `load_with_outcome` failed with `IoError` (e.g., transient permission error) or `UnsupportedVersion`, `save()` either bypassed the guard on read error or silently overwrote valid non-empty / newer-schema `progress.json` on disk.
  2. `ProgressStore::load_with_outcome` lacked a schema version check (`PROGRESS_VERSION`), so a future-version `progress.json` would be silently loaded or treated as corrupt if its entry shape changed.
- **Before:** `ProgressLoadOutcome` had no `UnsupportedVersion` variant, `load_with_outcome` never checked `version > PROGRESS_VERSION`, and `save` only backed up unparseable JSON while ignoring read errors and valid/newer existing files.
- **After:**
  - Added `ProgressLoadOutcome::UnsupportedVersion { found, supported }` and wired it into `ProgressStore::load`, `Library::load`, and `Yomu::with_dirs` (`src/app/state.rs`).
  - Added pre-deserialization `inspect_schema_version(&text)` check in `ProgressStore::load_with_outcome` (plus post-parse `store.version > PROGRESS_VERSION` check).
  - Aligned `ProgressStore::save` with `Library::save`: when `!self.verified_on_disk` and `file.exists()`, it propagates `fs::read_to_string` errors with context, refuses to overwrite `version > PROGRESS_VERSION`, refuses to overwrite non-empty valid `progress.json`, and backs up corrupt files before writing.
- **Regression Tests Added:**
  - `progress::tests::test_progress_missing_file_returns_missing`
  - `progress::tests::test_progress_unverified_save_refuses_to_overwrite_valid_existing_progress`
  - `progress::tests::test_progress_future_schema_version_is_unsupported_and_preserved`
  - `progress::tests::test_progress_permission_denied_load_and_save_preserves_original` (`#[cfg(unix)]`)

---

### D. Library Schema Compatibility — `src/library.rs`

- **Status:** Confirmed & Fixed
- **Root Cause:** `Library::load_metadata_with_outcome` ran `serde_json::from_str::<Library>(&text)` before checking `lib.version > LIBRARY_VERSION`. Any future schema (`version > LIBRARY_VERSION`) that altered field types in `Book`, `SourceKind`, or `Settings` failed full deserialization and triggered `backup_corrupt_file`, renaming the user's future-version `library.json` to `.corrupt`. The same gap existed in `Library::save`'s unverified-overwrite guard.
- **Before:** Full `serde_json::from_str::<Library>` ran before any version inspection.
- **After:** Added `pub(crate) fn inspect_schema_version(text: &str) -> Option<u32>` using a minimal `#[derive(Deserialize)] struct SchemaVersionHeader { version: Option<u32> }`. Both `Library::load_metadata_with_outcome` and `Library::save` check `inspect_schema_version` first, returning `LibraryLoadOutcome::UnsupportedVersion` (or refusing overwrite) without touching the file when `version > LIBRARY_VERSION`. Malformed JSON (`inspect_schema_version` returns `None`) still falls through to `CorruptedRecovered` / `CorruptedBackupFailed`.
- **Regression Test Added:** `library::tests::load_metadata_with_outcome_handles_schema_versions_and_malformed_json` (covers v3 current schema, v1 older supported schema, v4 future schema with unchanged fields, v13 future schema with changed field types, unverified save refusal, and malformed JSON backup).

---

### E. Cover Generation — `src/library.rs`

- **Status:** Confirmed & Fixed
- **Root Cause:** Both `ensure_covers_for_jobs` and `build_book` wrote cover JPEGs directly via `fs::write(&cover_path, ...)`. An interrupted write could leave a truncated `.jpg` on disk, which `if cover_path.exists() { continue; }` would permanently accept. In `build_book`, errors from `fs::write(&medium_path, &jpeg)` were also discarded (`let _ = ...`), setting `cover_written = true` even if the write failed.
- **Before:** Direct `fs::write` in `ensure_covers_for_jobs` and `build_book`.
- **After:** Replaced direct `fs::write` calls with `Library::write_bytes_atomically(..., "cover", &jpeg)` (unique temp file + `write_all` + `sync_all` + `atomic_replace` + Unix parent dir sync, with automatic temp-file cleanup on error). In `build_book`, a failed `medium_path` write now `continue`s instead of marking `cover_written = true`, and `small_path`/`large_path` fall back to `write_bytes_atomically` if `hard_link` fails.
- **Regression Test Added:** `library::tests::cover_generation_writes_atomically_without_leaving_temp_files` (verifies `build_book`, `ensure_covers_for_jobs`, absence of leftover `.tmp.` files, and `#[cfg(unix)]` read-only directory failure handling).

---

## 3. Files Modified

- `src/archive.rs`
- `src/pagecache.rs`
- `src/progress.rs`
- `src/library.rs`
- `src/app/state.rs` (exhaustive match arm for `ProgressLoadOutcome::UnsupportedVersion`)

---

## 4. Validation Results

All commands executed inside `devenv shell` after the final edit:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **475 active tests passed**, 0 failed (lib: 207 passed, 2 ignored; bin: 268 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly (`58.38s`) |

---

## 5. Remaining Limitations, Risks & Newly Observed Issues

- **Unix permission-based tests under root:** The `#[cfg(unix)]` permission tests in `src/progress.rs` and `src/library.rs` guard their read-only assertions on `fs::read_to_string`/`fs::write` actually failing, so if executed as `root` (UID 0) they safely no-op the permission-denied branch rather than failing spuriously.
- **Best-effort secondary cover sizes in `build_book`:** If `medium_path` succeeds atomically in `build_book` but `small_path` or `large_path` fails both `hard_link` and `write_bytes_atomically`, `build_book` still succeeds; missing `small`/`large` covers are lazily regenerated by `ensure_covers_for_jobs` when needed.
- **Wayland visual rendering:** Headless `TestAppContext` tests do not verify live Wayland compositor rendering (**UNVERIFIED** in this CLI-only run, though no UI rendering code was modified in Phase 1).
- **Deferred items (Phase 2+):** Non-critical findings from the initial audit (e.g., `detect_archive_format` case-sensitivity for `.Cbr`/`.Rar`, `Library::migrate` v1 `reading_direction` / `Settings::default` `group_series` discrepancy, and UI/app-layer improvements) remain untouched per Phase 1 scope.
