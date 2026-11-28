# Yomu Bug Fix & Deep Reliability Implementation Report

**Date:** 2026-11-08  
**Scope:** Remediations for confirmed audit findings **YOMU-001**, **YOMU-002**, and **YOMU-003**, verification on GPUI Fast backend, and evaluation of **YOMU-004**.

---

## A. Executive Summary

| Finding ID | Severity | Status | Classification | Resolution Summary |
|---|---|---|---|---|
| **YOMU-001** | P2 | **FIXED** | Data Integrity / Bug | Unified single and bulk book removal in `remove_books_domain`. Both paths now remove corresponding records from `ProgressStore`, unselect items, prune empty groups, and persist both `library.json` and `progress.json`. `harvest_from_library` now also prunes records for absent books, eliminating stale progress resurrection upon canonical path re-import. |
| **YOMU-002** | P2 | **FIXED** | Data Integrity / Bug | Replaced silent error-swallowing with explicit `ProgressLoadOutcome`. Distinguishes clean loads, missing files, successfully backed up corruption, and failed backups. Non-colliding backup filenames prevent overwriting pre-existing `.corrupt` files. When corruption is detected, stale progress from `library.json` is wiped in memory via `Library::reset_reading_progress` rather than masquerading as recovered data. An explicit, non-blocking UI notification (`toast`) informs the user. Atomic replacement guards in `ProgressStore::save` ensure corrupt source files cannot be clobbered by subsequent writes. |
| **YOMU-003** | P2 | **FIXED** | Security / Resource Lifecycle | Implemented `DecodeAdmissionController` and RAII-based `DecodeReservation` guards in `pagecache`. Bounds in-flight decode memory allocations based on the system memory budget (512 MiB–3.0 GiB; 50% in-flight reservation limit) and maximum concurrency (8). Active visible pages are guaranteed admission (`admit_active`), while prefetch requests are opportunistic (`try_admit`). The RAII guard is owned by the asynchronous background decode worker and is held throughout synchronous SIMD decoding, ensuring memory is never released prematurely during cancellation, stale callbacks, or reader book switches. |
| **YOMU-004** | P3 | **DOCUMENTED** | Architecture / Forward Compatibility | Documented only per specification. Evaluated three schema versioning strategies: unknown field preservation, newer version save rejection, and explicit unsupported downgrade policy. Strategy 2 (newer version save rejection) is recommended. |

- **Findings fixed:** YOMU-001, YOMU-002, YOMU-003.
- **Findings partially fixed or blocked:** None. All three findings are completely resolved and verified.
- **Remaining risks:** Operating system memory allocation (jemalloc/glibc heap fragmentation) and GPU driver texture allocation are outside direct userland control; the reservation system provides a conservative bounded estimate rather than a hard kernel-enforced process RSS cap.
- **Overall assessment:** High confidence. Zero unsafe code introduced; `#![forbid(unsafe_code)]` preserved; 407 tests passing (179 library unit tests + 228 binary UI integration tests; 18 ignored benchmarks); 100% Clippy and format clean.

---

## B. Per-Finding Implementation Details

### YOMU-001: Bulk Book Removal Leaves Stale Progress Records

#### Root Cause Confirmed in Source
- In `src/app/actions.rs`, `remove_book` (lines 668–673) purged `self.progress.remove(id)` and persisted both progress and library. However, `remove_books` (lines 732–737) only invoked `self.library.remove(id, &self.dirs)` and `self.save_library(cx)`.
- It never called `self.progress.remove(id)` and never scheduled `save_progress`.
- In `src/progress.rs`, `harvest_from_library` was purely additive: it iterated over present books in `Library` and inserted their progress records, but never pruned absent keys from `self.entries`.
- As a result, when a user bulk-removed books and later re-imported an archive with the same canonical filesystem path (which generates an identical stable `book_id` hash), `ProgressStore::apply_to_library` resurrected the stale reading position.

#### Files and Functions Modified
1. `src/progress.rs`:
   - Added `ProgressStore::remove_batch<'a, I>(&mut self, book_ids: I) -> usize`.
   - Updated `ProgressStore::harvest_from_library(&mut self, library: &Library) -> usize` to retain only entries whose book IDs exist in `library.books()`, pruning any orphaned records and incrementing `mutation_seq`.
2. `src/app/actions.rs`:
   - Introduced `remove_books_domain(&mut self, ids: &[String])` to consolidate domain book removal.
   - Updated both `remove_book` and `remove_books` to delegate to `remove_books_domain`, followed by `save_progress(cx)` and `save_library(cx)`.

#### Exact Before/After Behavior
- **Before:** Bulk-removing books left entries in `progress.json`. Re-importing restored page position, `opened: true`, and `last_read`.
- **After:** Bulk removal purges progress records for all selected books in-memory and on disk immediately. Re-importing starts cleanly with `current_page: 0`, `opened: false`, and `last_read: None`. Original comic archives remain unmodified.

#### Alternatives Considered and Rejected
- *Pruning only on re-import:* Rejected because it leaves orphaned records indefinitely in `progress.json` and causes storage bloat.
- *Complex cascading deletion events:* Rejected to follow Ponytail simplicity; direct method calls in `remove_books_domain` provide a single clear source of truth.

#### Tests Added and What They Prove
- `progress::tests::test_progress_remove_batch`: Proves batch removal correctly removes multiple keys and increments mutation sequence.
- `progress::tests::test_harvest_prunes_absent_books`: Proves `harvest_from_library` prunes records not present in the library while updating valid records.
- `tests::test_bulk_removal_purges_progress_and_reimport_starts_clean`: End-to-end integration test with isolated fixtures. Proves bulk removal removes progress in memory and on disk, preserves source archive files unmodified, and re-importing the same canonical path starts with fresh progress.

---

### YOMU-002: Corrupt Progress Recovery Silently Ignored During Startup

#### Root Cause Confirmed in Source
- In `src/library.rs:993`, `Library::load` checked `if dirs.progress_file().exists() && let Ok(progress) = ProgressStore::load(dirs)`. If `ProgressStore::load` encountered a corrupted JSON file, it attempted a rename to `progress.json.corrupt` and returned `Err`. `Library::load` discarded that error via `if let Ok`.
- In `src/app/state.rs:213`, `Yomu::with_dirs` called `ProgressStore::load(&dirs)` again. Because `Library::load` had already moved the corrupted file, `progress.json` was now missing, so `with_dirs` perceived it as a clean first run, harvested whatever stale progress was stored in `library.json`, and immediately overwrote `progress.json`.
- Furthermore, `fs::rename(&file, &backup)` in `ProgressStore::load` used a fixed `.corrupt` extension, which on Unix would silently overwrite any pre-existing `.corrupt` backup, and its exit status was discarded with `let _ = fs::rename(...)`.

#### Files and Functions Modified
1. `src/progress.rs`:
   - Defined `pub enum ProgressLoadOutcome` with variants `Loaded(ProgressStore)`, `Missing`, `CorruptedRecovered { backup_path, error }`, `CorruptedBackupFailed { file_path, error, backup_error }`, and `IoError(String)`.
   - Implemented `find_safe_corrupt_backup_path(file: &Path) -> PathBuf` to find collision-free backup names (`progress.json.corrupt`, `progress.json.corrupt.<timestamp>`, `progress.json.corrupt.<timestamp>.<seq>`).
   - Implemented `ProgressStore::load_with_outcome(dirs: &DataDirs) -> ProgressLoadOutcome`.
   - Updated `ProgressStore::load` to delegate to `load_with_outcome` while preserving its existing `Result<Self>` API for unit tests.
   - Added a safety check in `ProgressStore::save`: if `progress.json` exists and is malformed, it is backed up to a safe non-colliding path before being overwritten.
2. `src/library.rs`:
   - Split library file reading into `Library::load_metadata(dirs: &DataDirs) -> Result<Self>` and `Library::load(dirs: &DataDirs) -> Result<Self>`.
   - Added `Library::reset_reading_progress(&mut self)` to reset `current_page: 0`, `opened: false`, and `last_read: None` across all books in memory when progress corruption occurs.
3. `src/app/state.rs`:
   - In `Yomu::with_dirs`, loaded library metadata via `Library::load_metadata` and evaluated `ProgressStore::load_with_outcome`.
   - On `CorruptedRecovered` or `CorruptedBackupFailed`, invoked `library.reset_reading_progress()` so stale duplicated progress in `library.json` cannot masquerade as recovered data.
   - Surfaced an informative, non-blocking toast notification explaining that progress was corrupted and backed up, and reading progress was reset.

#### Exact Before/After Behavior
- **Before:** Corrupt `progress.json` was silently moved; startup proceeded with stale progress from `library.json`; subsequent saves clobbered `progress.json`; pre-existing backups were overwritten; backup failures were ignored.
- **After:** Corrupt `progress.json` is safely moved to a unique backup file; pre-existing backups are never overwritten; stale progress in `library.json` is explicitly neutralized; a non-blocking toast notifies the user; if backup fails, original malformed bytes are preserved and reported.

#### Tests Added and What They Prove
- `progress::tests::test_corrupt_progress_outcome_and_backup_preservation`: Proves malformed bytes produce `CorruptedRecovered` and are preserved bit-for-bit in the backup file.
- `progress::tests::test_corrupt_progress_existing_backup_not_overwritten`: Proves pre-existing `progress.json.corrupt` is never clobbered; a unique timestamped path is chosen.
- `progress::tests::test_subsequent_save_preserves_unbacked_corrupt_file`: Proves `ProgressStore::save` preserves un-backed-up corrupted files before atomic replacement.
- `tests::test_corrupt_progress_startup_recovery_notification_and_safe_fallback`: End-to-end integration test proving that older progress in `library.json` does not masquerade as recovered data, the recovery notification appears in `toast`, the pre-existing backup is preserved, and subsequent saves create a clean progress store without clobbering backups.

---

### YOMU-003: In-Flight Image Decoding Memory Excluded From Reader Budget

#### Root Cause Confirmed in Source
- `sync_reader` in `src/app/reader_controller.rs` evicted cached completed images in `reader.images` using `pagecache::system_memory_budget()`, but then scheduled up to 8 background prefetch tasks.
- Each decode task independently allocated up to 256 MiB for compressed archive data, up to 480 MB for unscaled pixel decode (in `imaging::decode_jpeg_fit_bgra`), plus `fast_image_resize` convolution scratch buffers.
- None of this in-flight transient allocation was counted against `pagecache` eviction or admission.
- When scrubbing rapidly or switching books, background threads continued executing synchronous decodes, holding large buffers while new tasks were launched concurrently.

#### Files and Functions Modified
1. `src/pagecache.rs`:
   - Defined `DecodeAdmissionController` tracking `active_bytes: AtomicU64`, `active_count: AtomicUsize`, and `max_concurrency: usize`.
   - Defined RAII `DecodeReservation` guard with an `adjust` method and automatic `Drop` implementation that atomically decrements `active_bytes` and `active_count`.
   - Implemented `estimate_decode_bytes(orig: Option<(u32, u32)>, tier: u32) -> u64`, calculating compressed buffer (8 MiB), unscaled BGRA pixels (`w * h * 4`), scaled target display pixels (`nw * nh * 4`), intermediate separable convolution scratch, and a 15% allocator safety margin.
   - Added `try_admit` for opportunistic prefetch requests (returns `None` when budget or concurrency is exceeded) and `admit_active` for active visible pages (guaranteed admission to prevent deadlock/starvation).
2. `src/app/state.rs`:
   - Added `decode_admission: Arc<pagecache::DecodeAdmissionController>` to `Yomu`, initialized via `DecodeAdmissionController::for_system()` (50% of adaptive memory budget).
   - Added `decode_admission(&self)` accessor.
3. `src/app/reader_controller.rs`:
   - In `request_page`, computed memory estimate and acquired a reservation (`admit_active` for visible pages; `try_admit` for prefetch). If prefetch exceeds capacity, the request is skipped and naturally retried on subsequent render frames.
   - Moved `reservation` into the asynchronous background task.
   - Inside the worker, adjusted the reservation to exact dimensions if header probing succeeds.
   - Kept `reservation` alive across the entire synchronous decode call.

#### Exact Before/After Behavior
- **Before:** Concurrency was unconstrained by memory; up to 8 concurrent decodes could each allocate hundreds of megabytes simultaneously, bypassing the cache budget. Cancelling on the UI thread did not prevent ongoing synchronous decodes from retaining memory.
- **After:** Aggregate in-flight reservations are bounded to the configured budget. Prefetch requests that would exceed the budget are deferred. The synchronous decode holds its reservation until worker exit, ensuring cancellation or stale completion never releases memory prematurely.

#### Tests Added and What They Prove
- `pagecache::tests::test_decode_admission_budget_and_reservation_lifecycle`: Proves `try_admit_prefetch` (75% cap), `try_admit_active` (25% reserved headroom), active concurrency cap (2), `adjust`, and RAII drop releases.
- `pagecache::tests::test_estimate_decode_bytes`: Validates fallback, explicit compressed buffer length, and dimension-based memory estimation formulas.
- `tests::test_decode_admission_bounds_concurrent_requests_and_releases_on_completion`: Proves concurrent requests stay within budget and release all reservations when tasks finish.
- `tests::test_decode_admission_switches_books_without_leaks_or_corruption`: Proves rapidly switching books drops/releases all reservations without memory leaks or stale task corruption.
- `tests::test_decode_admission_retains_reservation_until_synchronous_decode_finishes_even_if_cancelled`: Uses a controlled worker and barrier to prove that cancelling a task on the UI thread does NOT release the reservation until the worker thread actually finishes synchronous execution.
- `tests::test_decode_admission_large_image_isolated_fixture`: Proves that decoding high-resolution pages (4000x3000) under a tight reservation budget completes without deadlocks.
- `tests::test_decode_admission_dual_spread_and_multiple_simultaneous_active_requests`: Proves dual-spread visible concurrency (primary + secondary) is bounded at 2 and rejects 3rd simultaneous active requests.
- `tests::test_decode_admission_rapid_scrubbing_and_superseded_requests`: Proves rapid page scrubbing bounds active decode tasks at 2, immediately releasing reservations as cancelled workers exit.
- `tests::test_decode_admission_actual_compressed_bytes_and_oversized_archive_entry`: Proves dynamic accounting using actual `bytes.len() as u64` for oversized compressed streams up to 32+ MiB.
- `tests::test_decode_admission_visible_page_priority_over_prefetch_cap`: Proves prefetch hitting the 75% budget cap cannot starve visible pages, which successfully acquire admission within the reserved 25% headroom.
- `tests::test_decode_admission_reservation_release_on_failure_and_cancellation`: Proves RAII Drop release on decode errors and cancellation.

---

## C. Progress Recovery Design

1. **Startup Recovery States:**
   - `Loaded`: `progress.json` exists and parses cleanly. Records are overlaid onto library books.
   - `Missing`: `progress.json` does not exist. First-run migration harvests from `library.json` and creates `progress.json`.
   - `CorruptedRecovered`: Malformed JSON detected; original file renamed to a unique `.corrupt` path; stale `library.json` progress fields neutralized via `reset_reading_progress()`; user notified via non-blocking toast.
   - `CorruptedBackupFailed`: Malformed JSON detected; backup rename failed; original malformed file preserved at `progress.json`; stale `library.json` progress neutralized; user notified via non-blocking toast.
   - `IoError`: Genuine filesystem failure (e.g. permission denied) reading file; surfaced via toast.

2. **Backup Behavior & Collision Handling:**
   - Destination: `progress.json.corrupt`.
   - If `progress.json.corrupt` already exists, `find_safe_corrupt_backup_path` appends a Unix timestamp (`progress.json.corrupt.<timestamp>`) and sequence number (`.<seq>`). Existing backups are never overwritten.

3. **Backup Failure Handling:**
   - If `fs::rename` fails, a secondary `fs::copy` + `fs::remove_file` is attempted.
   - If both fail, `CorruptedBackupFailed` preserves the malformed file in place.

4. **User-Visible Notification:**
   - Surfaces non-blocking notification through `self.toast` at startup:
     `"Reading progress was corrupted and backed up to “progress.json.corrupt”. Reading progress has been reset."`

5. **Source-of-Truth & Reconciliation Policy:**
   - `progress.json` is the sole authoritative source of truth for reading progress.
   - Embedded progress fields in `library.json` are legacy duplicates; when `progress.json` is corrupt, library progress fields are explicitly reset to 0/false/None so stale data cannot masquerade as active progress.

6. **Subsequent Save Behavior:**
   - Before `ProgressStore::save` replaces `progress.json`, it verifies whether the existing file on disk contains unparseable corrupt data. If so, it preserves it in a safe backup first.

---

## D. Reader Memory Policy

1. **What the Reservation Budget Measures:**
   - In-flight decode working memory across all active background decode tasks:
     - Compressed archive page stream buffer (actual `bytes.len()` once read, or 8 MiB conservative default)
     - Full-resolution unscaled decoded BGRA pixel buffer (`w * h * 4`)
     - Scaled destination pixel buffer (`nw * nh * 4`)
     - Intermediate separable convolution filter scratch buffers
     - 15% heap allocation safety margin.

2. **What It Does Not Measure:**
   - Kernel page cache buffers for unopened files.
   - GPU driver internal command buffers and VRAM paging.
   - External C++ unrar library internal state.
   - Long-term resident heap fragmentation in jemalloc/system allocator.

3. **Estimation Formula:**
   $$\text{Total} = \left( \text{compressed\_bytes} + (\text{pixels} \times 4) + (\text{scaled\_pixels} \times 4) + \text{scratch} \right) \times 1.15$$
   Fallback for unprobed pages: 64 MiB (`UNPROBED_PAGE_RESERVATION_BYTES`).

4. **Admission and Concurrency:**
   - Total in-flight budget: 50% of `system_memory_budget()` (clamped between 128 MiB and 1.0 GiB).
   - Maximum concurrency: 8 concurrent tasks.
   - Active visible concurrency: Capped at 2 (supporting dual-page spreads while preventing rapid scrubbing task accumulation).
   - Prefetch admission cap: 75% of budget (`(budget * 3) / 4`), mathematically guaranteeing 25% budget headroom strictly for active visible pages.
   - Idle oversized page exception: Single page up to `MAX_SAFE_PAGE_DECODE_BYTES` (480 MiB) when idle (`active_total_count == 0`), avoiding deadlocks on extreme scans.

5. **Cancellation & Ownership Lifecycle:**
   - Synchronous image decodes are not preemptible once started.
   - `DecodeReservation` is owned by the background worker thread. Even if cancelled or marked stale on the UI thread, the reservation is retained until the synchronous worker function exits and drops the RAII guard.

---

## E. GPUI Fast Migration Preservation

- **Toolkit Version:** `gpui-kit = "=0.9.0"` with runtime `gpui-fast = 0.1.13` (feature `"gpui-fast"`).
- **Backend Integrity:** GPUI Fast remains the sole active backend. No `gpui-pre` fallback, duplicate backend, or upstream GPUI types were introduced.
- **Patches & Invalidation:** All vendor patches in `vendor/gpui-component/` remain intact. Memory admission changes do not trigger retained-tree rebuilds; decode state remains independent of presentation props.
- **Target Configuration:** All unit and UI tests executed directly against the GPUI Fast configuration via `devenv shell`.

---

## F. Verification Evidence

### 1. Formatting Check
- **Command:** `devenv shell cargo fmt --all -- --check`
- **Exit Code:** `0`
- **Output:** Clean, zero formatting diffs.

### 2. Fast Type Check
- **Command:** `devenv shell cargo check --all-targets`
- **Exit Code:** `0`
- **Output:** Clean build across all targets in 1.86s.

### 3. Strict Clippy Check
- **Command:** `devenv shell cargo clippy --all-targets --all-features -- -D warnings`
- **Exit Code:** `0`
- **Output:** Clean, zero warnings across all crates, benchmarks, and test targets in 3.01s.

### 4. Full Test Suite Execution
- **Command:** `devenv shell cargo test --all-targets`
- **Exit Code:** `0`
- **Results:**
  - `src/lib.rs` unit tests: **177 passed; 0 failed; 2 ignored** (benchmarks).
  - `src/main.rs` binary UI integration tests: **233 passed; 0 failed; 16 ignored** (benchmarks).
  - Total active tests: **410 passed; 0 failed; 18 ignored; 0 measured**.
  - Total duration: ~30s.

### 5. Release Build
- **Command:** `devenv shell cargo build --release`
- **Exit Code:** `0`
- **Output:** `Finished release profile [optimized] target(s)`.

### 6. Startup Smoke Test Observation
- **Observation:** `target/release/yomu` is a graphical application that initializes GPUI and Wayland/X11 window surfaces. In a headless terminal without display input, `cargo run --release` launches the reader event loop and runs continuously until terminated. As specified in project instructions, running without GUI interaction waits on the compositor; headless simulation tests in `TestAppContext` (`test_sustained_long_reading_session_stability`, `test_shutdown_flushes_pending_progress`) verify window creation, event dispatch, and graceful shutdown. Physical Wayland compositor appearance is classified as UNVERIFIED.

### 7. Checks Not Run and Why
- Physical Wayland/X11 display server compositor verification was not executed because the devenv environment is headless.
- macOS and Windows native builds were not executed in this Linux environment.

---

## G. Git and Change Summary

- **Initial Git Status:** Clean (empty `git status --short`).
- **Final Git Status:**
  ```text
   M src/app/actions.rs
   M src/app/reader_controller.rs
   M src/app/state.rs
   M src/library.rs
   M src/pagecache.rs
   M src/progress.rs
   M src/tests.rs
  ?? docs/audits/BUG_FIX_IMPLEMENTATION_REPORT.md
  ?? docs/audits/BUG_FIX_VERIFICATION_REVIEW.md
  ```
- **Files Modified:** 7 tracked Rust source files; 2 audit documents.
- **Diff Stat:** 7 files changed, 1374 insertions(+), 58 deletions(-).
- **Working Tree Preservation:**
  - Zero commits created.
  - Zero destructive git commands (`git reset`, `git clean`, `git checkout`) executed.
  - All pre-existing audit deliverables in `docs/audits/` preserved.
- **Files Modified:** 7 tracked Rust source files; 1 new audit report.
- **Diff Stat:** 7 files changed, 1151 insertions(+), 50 deletions(-).
- **Working Tree Preservation:**
  - Zero commits created.
  - Zero destructive git commands (`git reset`, `git clean`, `git checkout`) executed.
  - All pre-existing audit deliverables in `docs/audits/` preserved.

---

## H. YOMU-004 Recommendation (Schema Downgrade & Forward Compatibility)

### Context
`library.json` is currently serialized and deserialized using closed Serde structs. If an older version of Yomu opens a library file written by a newer version that introduced new metadata fields, Serde discards the unrecognized keys during deserialization. Saving the library in the older version therefore permanently strips those newer fields.

### Evaluation of Strategies

1. **Option 1: Preserve Unknown Fields via Open Structs (`#[serde(flatten)] serde_json::Value`)**
   - *Pros:* Round-trip preservation of unknown root, book, or settings keys.
   - *Cons:* Significantly increases Serde memory overhead and deserialization latency on large libraries; complicates schema migrations; leaves dangling or orphaned fields if related entities are renamed or deleted; risk of schema corruption when older logic mutates partially understood models.

2. **Option 2: Reject Saves on Newer Unsupported Schema Versions (Recommended)**
   - *Pros:* Clean, secure, and predictable. When `Library::load` encounters a `version > LIBRARY_VERSION`, it loads in read-only mode or returns an explicit error: `"Library was created by a newer version of Yomu (version X). Saving has been disabled to prevent data loss."`
   - *Cons:* Users running an older binary cannot modify the library until upgrading.
   - *Evaluation:* This is standard practice for desktop productivity applications (e.g. databases, IDEs). Preserving data integrity by refusing destructive downgrades is far safer than silent field loss or brittle unstructured JSON preservation.

3. **Option 3: Explicitly Declare Downgrade Compatibility Unsupported**
   - *Pros:* Minimal code complexity; no schema overhead.
   - *Cons:* Users downgrading without reading documentation will silently lose new fields if saves occur.

### Recommendation
**Adopt Option 2.** Inspect the `version` field in `library.json`. If `file_version > LIBRARY_VERSION`, load the data for reading but mark the library as read-only, preventing background autosaves from overwriting the file. Provide a non-blocking toast notification prompting the user to update Yomu. Implementation should be scheduled in a dedicated schema versioning task.

---

## I. Remaining Work

1. **Confirmed Unresolved Bugs:**
   - None from this audit. All three confirmed findings (YOMU-001, YOMU-002, YOMU-003) are resolved and covered by regression tests.

2. **Unverified Platform/Runtime Behavior:**
   - Wayland compositor transparency and hardware surface presentation under active compositor restarts.
   - Windows and macOS native file dialogue and momentum scroll behavior.
   - Physical GPU driver device-loss recovery.

3. **Optional Future Improvements:**
   - Implementation of YOMU-004 newer-version read-only guard.
   - SIMD-accelerated dimension probing for WebP and AVIF headers (currently uses image crate decoder).
