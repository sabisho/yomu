# Yomu — Wave 2 Remediation Report

**Date:** 2026-12-01  
**Base Commit:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (combined Wave 1 + Wave 2 uncommitted working tree, ready for review)  
**Scope:** Wave 1 Regression Review + Wave 2 (`AUDIT-011`, `AUDIT-012`, `AUDIT-013`, `AUDIT-005`, `AUDIT-003`, plus Wave 1 `AUDIT-002` continuous-mode `is_visible` refinement)

---

## 1. Wave 1 Regression Review (Mandatory Gate)

| Area | Verdict | Notes |
|---|---|---|
| **Library load failure lifecycle (`AUDIT-006`)** | **Verified correct** | `library_load_failed` set in `Yomu::with_dirs` and guarded in `save_library`, `save_library_sync`, `save_library_debounced`; legitimate `progress.set` / `remove` / `clear` unaffected. |
| **Import cancellation (`AUDIT-004`)** | **Verified correct** | `clear_all_data` cancels `import_cancel` and resets `importing`/`imported_count`; `import_paths` gates books, saves, and toasts on `Arc::ptr_eq` and `!cancel_ui.load(...)`. |
| **Reader memory budgeting (`AUDIT-002`)** | **Defect found → Fixed in Wave 2** | Continuous mode passed `is_visible = true` for all `vis_start..=vis_end`, while `plan_eviction_with_keep` only unconditionally preserves `reader.page`. Tightened to `is_visible = (ix == reader.page)` with `test_audit_002_continuous_zoomed_out_only_active_page_bypasses_vram_budget`. |
| **Page-dimension persistence (`AUDIT-015`)** | **Verified correct** | `pages_listed` and `page_decoded` check `library.get` immutably before `get_mut`; `save_library_debounced` called only when `page_dimensions` changes. |
| **Overlay lifecycle & focus (`AUDIT-007`)** | **Verified correct** | `series-cancel`, `properties-close`, `help-close` use `close_overlay_window`; `series-save` closes dialog and focuses `this.focus_handle`. |

---

## 2. Wave 2 Findings Selected & Resolved

| ID | Severity | Status | Changed Files | Regression Tests |
|---|---|---|---|---|
| `AUDIT-011` | HIGH | **FIXED** | `vendor/unrar/src/open_archive.rs` | `unrar::open_archive::tests::callback_processdata_null_pointer_guarded` |
| `AUDIT-012` | HIGH | **FIXED** | `vendor/unrar/src/pathed/{linux.rs, all.rs}`, `vendor/unrar/src/open_archive.rs` | `unrar::open_archive::tests::open_path_with_nul_returns_err` |
| `AUDIT-013` | HIGH | **FIXED** | `src/archive.rs` | `archive::tests::list_zip_pages_enforces_max_archive_entries_limit` |
| `AUDIT-005` | HIGH | **FIXED** | `src/app/reader_controller.rs` | `app::reader_controller::tests::test_audit_005_cleanup_current_reader_offloads_rar_session_drop` |
| `AUDIT-003` | HIGH | **FIXED** | `src/app/reader_controller.rs` | `app::reader_controller::tests::test_audit_003_continuous_arrive_requests_target_page_and_guards_scroll_shift` |
| `AUDIT-002` *(refinement)* | HIGH | **FIXED** | `src/app/reader_controller.rs` | `app::reader_controller::tests::test_audit_002_continuous_zoomed_out_only_active_page_bypasses_vram_budget` |

---

## 3. Root Causes & Implementation Details

- **`AUDIT-011` (`vendor/unrar/src/open_archive.rs`):** `UCM_PROCESSDATA` dereferenced `slice_from_raw_parts(p1 as *const u8, len)` without checking `p1 != 0` (UB when `p1 == 0`), `UCM_CHANGEVOLUMEW` omitted `p1 != 0`, and `read_prefix` / `read_header` / `process_file_raw` left stack `&mut user_data` pointers registered via `RARSetCallback`. Guarded `p1 == 0` in both callbacks and added RAII `CallbackGuard` to clear `RARSetCallback(handle, None, 0)` on exit.
- **`AUDIT-012` (`vendor/unrar/src/pathed/{linux.rs, all.rs}`, `open_archive.rs`):** `pathed::construct` and `CString::new(pw)` panicked on interior NUL bytes. Converted `pathed::construct` and `preprocess_extract` to return `UnrarResult` (`Code::BadData`), propagated via `?` in `OpenArchive::new`, `extract_to`, and `dir_extract`.
- **`AUDIT-013` (`src/archive.rs`):** Added `pub const MAX_ARCHIVE_ENTRIES: usize = 100_000;` and enforced it in `list_zip_pages_with_limit`, `list_rar_pages`, `read_comic_info`, and `rar_worker_loop` (`known_positions.len() < MAX_ARCHIVE_ENTRIES`).
- **`AUDIT-005` (`src/app/reader_controller.rs`):** `cleanup_current_reader` dropped `Arc<RarSession>` synchronously on the UI thread, risking `RarSession::drop`'s `JoinHandle::join()` stall. Offloaded `reader.rar_session.take()` drop onto a `"rar-session-drop"` background thread while keeping `RarSession::drop` deterministic for `src/archive.rs` tests.
- **`AUDIT-003` (`src/app/reader_controller.rs`):** When `reader.continuous && reader.arrive.is_some()`, `sync_reader` now centers `keep` and `visible_continuous` around `reader.page` instead of `reader.off.1 = 0.0`, and `page_decoded` guards continuous scroll-offset compensation with `reader.arrive.is_none()`.

---

## 4. Validation Matrix (`devenv shell`)

| Command | Result | Details |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | **PASS (exit 0)** | Clean |
| `devenv shell cargo check --all-targets` | **PASS (exit 0)** | Clean |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS (exit 0)** | Zero warnings |
| `devenv shell cargo test --all-targets` | **PASS (exit 0)** | **541 active tests passed** (227 lib + 314 bin), 0 failed, 20 ignored (561 total) |
| `devenv shell cargo test --manifest-path vendor/unrar/Cargo.toml --lib` | **PASS (exit 0)** | **7 passed; 0 failed** (includes `callback_processdata_null_pointer_guarded` and `open_path_with_nul_returns_err`) |
| `devenv shell cargo build --release` | **PASS (exit 0)** | Built in 2m 13s |
| `devenv shell cargo test -p gpui-fast-wgpu` | **FAIL (exit 101)** | Pre-existing upstream missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |

---

## 5. Independent Review & Deferred Findings

- **Independent Review Verdict:** All 6 Wave 2 items (`AUDIT-011`, `AUDIT-012`, `AUDIT-013`, `AUDIT-003`, `AUDIT-002` refinement, and `AUDIT-005` after adding its regression test) were **APPROVED**.
- **Environmental Notes:** `vendor/unrar/src/pathed/all.rs` is non-Linux-only and was not compiled on this Linux host. `gpui-fast-wgpu` tests remain blocked by the missing upstream fixture.
- **Deferred High Findings (Recommended Wave 3 — UI/UX & Focus):** `AUDIT-008` (`MangaDetails` reachability), `AUDIT-009` (`main-search-input` focus desync), `AUDIT-010` (dialog `Tab`/destructive `Enter`/`dialog-layer` shortcuts), followed by Wave 4 (`AUDIT-014` OpenGL `RENDER_ATTACHMENT`, `AUDIT-016` batch removal) and Wave 5 (`AUDIT-017`–`AUDIT-022`).
