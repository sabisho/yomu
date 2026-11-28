# Yomu — Stage 1: Critical Correctness & Reliability Remediation Report

**Date:** 2026-11-25  
**Scope:** Stage 1 remediation of all 10 verified critical and high-severity findings from the architectural audit (`src/` core domain, `src/app/` orchestration, `src/main.rs`, and `src/app/views/`).

---

## 1. Executive Summary

All 10 Stage 1 findings were independently audited against the current repository state, **all 10 were confirmed**, and all 10 have been fixed across four isolated implementation batches (A–D) without introducing `unsafe` Rust, new dependencies, or UI-thread blocking I/O.

- **Batch A (Persistence & Shutdown Reliability):** Fixed silent `progress.json` save failures on quit, wired `ForceQuit` recovery through `prompt_confirm` so the native alert dialog actually opens, replaced all 6 production `Mutex::lock().unwrap()` calls with poison-recovering locking, and updated `Library::load_metadata` to preserve existing corrupt backups and report rename failures honestly.
- **Batch B (Image Decoding & Concurrency):** Closed the `DecodeAdmissionController::try_admit_active` oversized-page concurrency race, ensured cancelled/stale `page_decoded` completions call `cx.notify()` so deferred requests retry, and replaced the fixed 32-element `sync_reader` dispatch cap with chunked stack iteration.
- **Batch C (Archive Security & Unicode Search):** Added `resolve_safe_folder_entry` (traversal + symlink-escape + `MAX_PAGE_BYTES` checks) to `SourceKind::Folder` reads and probes, added `is_safe_archive_entry_name` to ZIP dimension probing, and moved the UTF-8 byte-length early return inside the ASCII fast-path in `contains_ignore_case`.
- **Batch D (UI-Thread Filesystem Traversal):** Removed synchronous `dirs.cache_size_bytes()` from `render_settings_content`, replacing it with an asynchronously populated `cached_cover_bytes` cache refreshed off the UI thread.

The full validation matrix (`cargo fmt --all -- --check`, `cargo check --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-targets`) passed with exit code `0`: **420 active tests passing** (182 lib + 238 bin), `0` failed, and `18` ignored opt-in benchmarks (`438` total).

---

## 2. Findings & Validation Status

| # | Finding | Original Severity | Validation Status |
|---|---|---|---|
| 1 | Synchronous filesystem traversal in Settings (`render_settings_content` -> `cache_size_bytes`) | Critical | **Confirmed** |
| 2 | Broken `ForceQuit` recovery dialog on quit save failure (`request_quit`) | High | **Confirmed** |
| 3 | Silent `progress.json` persistence failure during shutdown (`request_quit`) | High | **Confirmed** |
| 4 | Deferred image decoding stalls after task cancellation (`request_page` / `page_decoded`) | High | **Confirmed** |
| 5 | Silent 32-page truncation in continuous reading mode (`sync_reader`) | High | **Confirmed** |
| 6 | Persistence mutex poisoning panics (`Mutex::lock().unwrap()` in `persistence.rs`) | High | **Confirmed** |
| 7 | Decode admission concurrency race in oversized-page exception (`try_admit_active`) | High | **Confirmed** |
| 8 | Missing path-traversal, symlink, and `MAX_PAGE_BYTES` guards on folder reads & folder/ZIP probes | High | **Confirmed** |
| 9 | Premature UTF-8 byte-length check breaking Unicode case-insensitive search (`contains_ignore_case`) | High | **Confirmed** |
| 10 | Corrupt `library.json` backup overwrite & dishonest rename-failure reporting (`load_metadata`) | High | **Confirmed** |

---

## 3. Root Causes, Files Modified, and Technical Fixes

### Batch A: Persistence and Shutdown Reliability (Issues 2, 3, 6, 10)

- **Files Modified:** `src/app/persistence.rs`, `src/library.rs`
- **Issue 2 (`ForceQuit` dialog):**
  - *Root Cause:* `Yomu::request_quit` assigned `this.overlay = Some(Overlay::Confirm(...))` and called `cx.notify()`, but `Yomu::render` never renders `self.overlay` directly (dialogs are opened via `window.open_alert_dialog`).
  - *Fix:* Replaced direct `this.overlay` assignment on quit failure with `this.prompt_confirm(ConfirmDialog { ..., action: ConfirmAction::ForceQuit }, cx)`, which both updates `self.overlay` and opens the native GPUI Kit alert dialog on the window.
- **Issue 3 (Silent `progress.json` failure on quit):**
  - *Root Cause:* `request_quit` logged `progress.save(&dirs)` errors with `eprintln!` and continued to `cx.quit()`.
  - *Fix:* Captured `progress_err` alongside `library.save(&dirs)` (`lib_res`) so `library.json` is still flushed even if `progress.json` fails, and returned `Err` if either persistence target fails, triggering the `ForceQuit` recovery flow.
- **Issue 6 (Mutex poisoning):**
  - *Root Cause:* Six production calls to `.lock().unwrap()` on `write_lock` and `progress_write_lock` in `src/app/persistence.rs` would panic if a prior worker panicked while holding the lock.
  - *Fix:* Added `Yomu::lock_unpoisoned` using `.lock().unwrap_or_else(|poisoned| { ... poisoned.into_inner() })` and routed all 6 persistence lock acquisitions through it.
- **Issue 10 (Corrupt `library.json` backup):**
  - *Root Cause:* `Library::load_metadata` used a fixed `file.with_extension("json.corrupt")` path (clobbering prior backups) and ignored `fs::rename` errors while claiming `"moved it to ..."`.
  - *Fix:* Reused `crate::progress::find_safe_corrupt_backup_path(&file)` and matched on `fs::rename(&file, &backup)` to report backup success vs. failure accurately while preserving the original file if rename fails.

### Batch B: Image Decoding and Concurrency (Issues 4, 5, 7)

- **Files Modified:** `src/pagecache.rs`, `src/app/reader_controller.rs`
- **Issue 7 (`DecodeAdmissionController::try_admit_active` race):**
  - *Root Cause:* `total_count` was snapshotted before incrementing `active_total_count`, and the `active_bytes` CAS loop allowed the oversized-page fallback (`total_count == 0 && estimated_bytes <= MAX_SAFE_PAGE_DECODE_BYTES`) without verifying `active_bytes` was still `0` or no other task had entered.
  - *Fix:* Tightened the oversized-page fallback condition to require `total_count == 0 && current_bytes == 0 && self.active_total_count.load(Ordering::Acquire) == 1 && estimated_bytes <= MAX_SAFE_PAGE_DECODE_BYTES`, preventing concurrent reservations from stacking on top of an oversized reservation.
- **Issue 4 (Deferred decode stalls):**
  - *Root Cause:* When a cancelled or superseded decode task completed and dropped its `DecodeReservation`, `Yomu::page_decoded` returned early at `if reader.book_id != book_id` and `if !is_current || was_cancelled` without calling `cx.notify()`, leaving deferred `request_page` calls unretried when no animation was active.
  - *Fix:* Added `cx.notify()` before early return in both guards so `sync_reader` re-evaluates and retries deferred page requests.
- **Issue 5 (32-page continuous mode truncation):**
  - *Root Cause:* `Yomu::sync_reader` copied `reader.wanted_scratch` into a single fixed `[(usize, u32); 32]` stack array, silently dropping any entries beyond index 31.
  - *Fix:* Replaced the single copy with a `while offset < total_wanted` chunked loop using the same 32-element stack buffer, dispatching all wanted pages with zero heap allocations.

### Batch C: Archive Security and Unicode Search (Issues 8, 9)

- **Files Modified:** `src/archive.rs`, `src/search.rs`
- **Issue 8 (Folder & ZIP path traversal / size bounds):**
  - *Root Cause:* `read_page_with_session` (`SourceKind::Folder`) and `probe_page_dimensions` (`SourceKind::Folder`, `ArchiveFormat::Zip`) did not validate entry names with `is_safe_archive_entry_name`, and `SourceKind::Folder` used unbounded `fs::read(&full)` without checking `MAX_PAGE_BYTES` or symlink escapes.
  - *Fix:* Added `resolve_safe_folder_entry(root, name)` (validating `is_safe_archive_entry_name` and verifying canonicalized target paths remain within `root.canonicalize()`), enforced `MAX_PAGE_BYTES` metadata + `.take(MAX_PAGE_BYTES + 1)` streaming caps on folder reads, and added `is_safe_archive_entry_name` validation to `probe_page_dimensions` for ZIP archives.
- **Issue 9 (Unicode case-insensitive search):**
  - *Root Cause:* `contains_ignore_case` checked `if haystack.len() < needle.len() { return false; }` before `if haystack.is_ascii() && needle.is_ascii()`, causing false negatives when Unicode case-folding reduces UTF-8 byte length (e.g., Kelvin sign `K` U+212A vs `k`, `İ` U+0130 vs `i\u{0307}`, `ẞ` U+1E9E vs `ß`).
  - *Fix:* Moved the byte-length check inside the `is_ascii()` fast-path.

### Batch D: UI-Thread Filesystem Traversal (Issue 1)

- **Files Modified:** `src/app/state.rs`, `src/app/views/settings.rs`, `src/main.rs`
- **Issue 1 (`render_settings_content` synchronous disk scan):**
  - *Root Cause:* `Yomu::render_settings_content` called `self.dirs.cache_size_bytes()` (`dir_size_recursive` over `covers_dir`) synchronously on every render frame.
  - *Fix:* Added `cached_cover_bytes: Option<u64>` and `cover_bytes_seq: u64` with `Yomu::refresh_cover_cache_size(&mut self, cx)` on `src/app/state.rs`. `render_settings_content` now reads `self.cached_cover_bytes` without disk I/O (displaying `"Calculating…"` until populated), and refreshes asynchronously when Settings opens, when switching to the Advanced tab, and after `clear_thumbnail_cache` / `clear_all_data`.

---

## 4. Regression Tests Added

1. `app::persistence::tests::test_progress_save_failure_during_quit_triggers_force_quit_dialog` (`src/app/persistence.rs`) — verifies `progress.json` write failure aborts quit, resets `is_quitting`, and opens `ConfirmAction::ForceQuit`.
2. `app::persistence::tests::test_persistence_mutex_poison_recovery` (`src/app/persistence.rs`) — poisons `write_lock` from a panicking thread and verifies subsequent saves succeed cleanly.
3. `library::tests::test_load_metadata_preserves_existing_corrupt_backup` (`src/library.rs`) — verifies a second corrupt `library.json` does not overwrite an existing `library.json.corrupt`.
4. `library::tests::test_load_metadata_reports_rename_failure_honestly` (`src/library.rs`, `#[cfg(unix)]`) — verifies read-only parent directory rename failure does not report a successful move and preserves the original file.
5. `pagecache::tests::test_oversized_active_page_admission_and_concurrent_budget_safety` (`src/pagecache.rs`) — verifies idle oversized active-page admission and 8-thread high-contention budget safety.
6. `app::reader_controller::tests::test_sync_reader_dispatches_more_than_32_pages_in_continuous_mode` (`src/app/reader_controller.rs`) — verifies 60 short continuous pages dispatch >32 requests without truncation.
7. `app::reader_controller::tests::test_cancelled_decode_completion_notifies_for_deferred_retry` (`src/app/reader_controller.rs`) — verifies completing a cancelled decode wakes the view and retries a previously deferred page.
8. `search::tests::matches_unicode_case_folding_changing_byte_length` (`src/search.rs`) — verifies `K`/`k`, `İ`/`i\u{0307}`, and `ẞ`/`ß` matching.
9. `archive::tests::test_folder_and_zip_reject_traversal_and_oversized_folder_page` (`src/archive.rs`) — verifies `../`, `/etc/passwd`, Unix symlink escapes, sparse `MAX_PAGE_BYTES + 1` folder pages, and ZIP probe traversal rejection.
10. `app::views::settings::tests::test_settings_render_uses_async_cached_cover_size` (`src/app/views/settings.rs`) — verifies `render_settings_content` does not synchronously populate `cached_cover_bytes`, while `refresh_cover_cache_size` populates it asynchronously.

---

## 5. Validation Commands & Results

Executed inside `devenv shell` after the final edit:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed |
| `devenv shell cargo check --all-targets` | `0` | Passed |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed (0 warnings) |
| `devenv shell cargo test --all-targets` | `0` | **420 passed, 0 failed, 18 ignored** (`yomu` lib: 182 passed / 2 ignored; `yomu` bin: 238 passed / 16 ignored) |

---

## 6. Remaining Issues, Limitations, and Next Steps

- **Environmental Limitation:** All UI and dialog tests ran headlessly via `gpui_kit::TestAppContext`; physical Wayland/X11 compositor rendering of the `ForceQuit` alert dialog and `"Calculating…"` label in Settings remains **UNVERIFIED** on a live desktop session.
- **Pre-existing Uncommitted Changes:** Existing user modifications in `src/app/actions.rs`, `src/app/reader_controller.rs`, `src/app/state.rs`, `src/library.rs`, `src/pagecache.rs`, `src/progress.rs`, `src/tests.rs`, and untracked audit reports were preserved untouched.
- **Recommended Next Steps (Stage 2+):**
  1. Address medium-severity UI/keybinding bugs from the architectural audit (`MangaDetails` tab switching, overlapping reader `info` / `vim_status` pills, `advance_animations` `vp.width`, `search_active` outside Library view, and `Overlay::Settings` Enter handling).
  2. Eliminate double I/O in `ProgressStore::save` (reading and parsing `progress.json` before every save) and $O(N^2)$ book index lookups in `LibraryRowCache`.
  3. Decompose `Yomu` god-object state and relocate remaining orchestration out of `src/main.rs`.
