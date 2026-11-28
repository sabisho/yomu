# Phase 7 Implementation Report — Reliability, Persistence & Recovery

**Date:** 2026-11-27  
**Scope:** Persistence safety guards, schema-version & corruption recovery, import cancellation cleanup, background save error visibility, and deterministic regression tests.

---

## 1. Summary of Findings

Completed the read-only audit in [`docs/audits/PHASE_7_RELIABILITY_AUDIT.md`](PHASE_7_RELIABILITY_AUDIT.md). Verified that atomic temp-file writes (`Library::write_bytes_atomically`), `ProgressStore` recovery (`verified_on_disk`), archive path/decompression bomb protections, and 4-tier graceful shutdown were already solid, and identified 4 concrete reliability gaps:
1. `Library` lacked `LibraryLoadOutcome`, `UnsupportedVersion` protection, `fs::copy` backup fallback, and a `verified_on_disk` save guard.
2. Cancelled imports right after `build_book` could leave orphaned cover thumbnails on disk.
3. Background save failures (`flush_save_background`, `flush_progress_background`) were only logged via `eprintln!` and not surfaced to the user.
4. Startup `progress.json` migration write errors were silently discarded via `let _ = store.save(&dirs);`.

---

## 2. Implemented Fixes & Why They Were Necessary

1. **`LibraryLoadOutcome` & `verified_on_disk` Guard (`src/library.rs`, `src/progress.rs`):**
   - Shared `VerifiedDiskFlag` (`src/progress.rs`) with `Library` (`src/library.rs`).
   - Added `LibraryLoadOutcome` (`Loaded`, `Missing`, `CorruptedRecovered`, `CorruptedBackupFailed`, `UnsupportedVersion`, `IoError`) and `Library::load_metadata_with_outcome`.
   - Added `fs::copy` + `fs::remove_file` fallback when `fs::rename` fails during corrupt `library.json` backup.
   - Added `UnsupportedVersion` check (`lib.version > LIBRARY_VERSION`) so older builds never downgrade or overwrite a newer-schema `library.json`.
   - Added `verified_on_disk` safety checks in `Library::save`: refuses to overwrite newer-schema files or non-empty libraries when `self` was loaded unverified/empty, and backs up corrupt files before writing.
2. **Import Cancellation Cover Cleanup (`src/library.rs`):**
   - Added `DataDirs::remove_book_covers(&self, id: &str)` (shared with `Library::remove`) and called it in `import_paths_with_progress_cancellable` if cancelled immediately after `build_book`.
3. **Save Error Visibility (`src/app/persistence.rs`, `src/app/state.rs`):**
   - Updated `flush_progress_background` and `flush_save_background` to surface background save failures to the user via `this.show_toast(...)` when `!this.is_quitting`.
   - Updated `Yomu::with_dirs` startup progress migration to include any `store.save(&dirs)` error in the startup toast.

---

## 3. Files & Subsystems Changed

- [`docs/audits/PHASE_7_RELIABILITY_AUDIT.md`](PHASE_7_RELIABILITY_AUDIT.md) — Stage A read-only reliability audit.
- [`src/progress.rs`](../../src/progress.rs) — Made `VerifiedDiskFlag` `pub(crate)` for sharing with `Library`.
- [`src/library.rs`](../../src/library.rs) — Added `LibraryLoadOutcome`, `load_metadata_with_outcome`, `verified_on_disk` save guards, `DataDirs::remove_book_covers`, import-cancel cover cleanup, and 3 regression tests.
- [`src/app/state.rs`](../../src/app/state.rs) — Surfaced startup progress migration save failure in `prog_toast`.
- [`src/app/persistence.rs`](../../src/app/persistence.rs) — Surfaced background `library.save` / `progress.save` errors via `show_toast` when `!is_quitting`.
- [`docs/agent-handoff.md`](../agent-handoff.md) — Updated test baseline and Phase 7 completion summary.

---

## 4. Tests Added & What They Verify

Added 3 deterministic tests in [`src/library.rs`](../../src/library.rs):
1. `unsupported_schema_version_is_preserved_and_refuses_overwrite` — Verifies `Library::load_metadata_with_outcome` returns `UnsupportedVersion`, `Library::save` refuses overwrite, and original `library.json` bytes remain untouched.
2. `unverified_empty_library_refuses_to_overwrite_non_empty_library` — Verifies an unverified empty `Library` cannot overwrite a valid non-empty `library.json` on disk.
3. `corrupt_library_save_backs_up_before_writing` — Verifies saving over an unbacked corrupt `library.json` preserves the corrupt bytes in `library.json.corrupt*` before writing the new file.

---

## 5. Full Validation Results

Executed inside `devenv shell`:
- `cargo fmt --all -- --check` — **exit code 0**
- `cargo check --all-targets` — **exit code 0**
- `cargo check --bin yomu --features x11` — **exit code 0**
- `cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `cargo test --all-targets` — **exit code 0**
  - `src/lib.rs` (`--lib`): **193 passed, 0 failed, 2 ignored**
  - `src/main.rs` (`--bin yomu`): **258 passed, 0 failed, 16 ignored**
  - **Total:** **451 active tests passing**, 0 failed, 18 ignored benchmarks.
- `cargo build --release --bin yomu` — **exit code 0**

---

## 6. Remaining Limitations & Unverified Scenarios

- Real hardware power-loss / kernel crash mid-`fsync` or mid-`rename` cannot be reproduced in automated tests.
- Physical cross-filesystem / network-mounted (`NFS`/`SMB`) locking and Windows antivirus sharing violations are not tested on native Windows/network filesystems here (`atomic_replace_with_retry` is tested deterministically via fault injection).
- Interactive Wayland visual appearance of error toasts remains **UNVERIFIED**.

---

## 7. Compatibility & Migration Considerations

- Fully backwards-compatible with existing v0–v3 `library.json` and v1 `progress.json` files.
- Future schema versions (`version > LIBRARY_VERSION`) are now safely rejected and preserved on disk rather than downgraded.
