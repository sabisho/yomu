# Yomu — Wave 1 Remediation Report

**Date:** 2026-12-01  
**Base Commit:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (uncommitted working tree, ready for review)  
**Scope:** Wave 1 — `AUDIT-001`, `AUDIT-006`, `AUDIT-007`, `AUDIT-002`, `AUDIT-004`, `AUDIT-015`

---

## 1. Findings Addressed & Status

| ID | Severity | Status | Changed Files | Regression Tests |
|---|---|---|---|---|
| `AUDIT-001` | CRITICAL | **FIXED** | `src/ui/library_view.rs` | `ui::library_view::tests::test_book_and_folder_cards_and_rows_construct_without_skeleton` + live Wayland CPU re-measurement |
| `AUDIT-006` | HIGH | **FIXED** | `src/app/state.rs`, `src/app/persistence.rs` | `app::persistence::tests::{test_unsupported_library_version_preserves_progress_on_save, test_corrupted_library_preserves_progress_on_save, test_healthy_library_still_harvests_and_prunes_progress}` |
| `AUDIT-007` | HIGH | **FIXED** | `src/app/actions.rs` | `app::actions::tests::{test_series_cancel_button_clears_overlay_and_restores_focus, test_series_save_button_clears_overlay_and_restores_focus, test_properties_close_button_clears_overlay_and_restores_focus, test_help_close_button_clears_overlay_and_restores_focus}` |
| `AUDIT-004` | HIGH | **FIXED** | `src/app/import.rs` | `app::import::tests::{test_clear_all_data_cancels_active_import_and_keeps_library_empty, test_clear_all_data_allows_immediate_reimport_without_stale_cancellation}` |
| `AUDIT-002` | HIGH | **FIXED** | `src/app/reader_controller.rs` | `app::reader_controller::tests::test_sync_reader_omits_excess_prefetch_pages_within_vram_budget` |
| `AUDIT-015` | HIGH | **FIXED** | `src/app/reader_controller.rs` | `app::reader_controller::tests::{test_page_decoded_with_existing_dimensions_does_not_bump_mutation_seq, test_page_decoded_with_new_dimensions_inserts_and_schedules_save}` |

---

## 2. Root Causes & Implementation Details

- **`AUDIT-001` (`src/ui/library_view.rs`):** `Skeleton::render` in `vendor/gpui-component/src/skeleton.rs:37-58` unconditionally attaches a 2s repeating `Animation::repeat()` while `src/main.rs:1164` sets `cx.set_reduce_motion(false)`. Replaced all 4 unconditional `Skeleton::new()` siblings behind `img(...)` (`render_book_card`, `render_book_list_row`, `render_folder_card`, `render_folder_list_row`) with static `div().absolute().size_full().rounded(...).bg(with_alpha(colors.surface, 0.5))` and removed the unused `Skeleton` import.
- **`AUDIT-006` (`src/app/state.rs`, `src/app/persistence.rs`):** Failed `Library::load_metadata` fell back to empty `Library::default()` while `ProgressStore` loaded healthy `progress.json`; subsequent `save_library`/`save_library_sync`/`save_library_debounced` ran `harvest_from_library(&self.library)` and wiped `progress.json`. Added `Yomu::library_load_failed: bool` and guarded `harvest_from_library` with `if !self.library_load_failed`.
- **`AUDIT-007` (`src/app/actions.rs`):** `series-cancel`, `properties-close`, and `help-close` called raw `window.close_dialog(cx)`, bypassing `Dialog::on_close` and leaving `Yomu.overlay` `Some(...)`. Routed all three through `this.close_overlay_window(window, cx)`, ensured `series-save` restores focus to `this.focus_handle`, and added `.debug_selector(...)` on the 4 footer buttons.
- **`AUDIT-004` (`src/app/import.rs`):** `clear_all_data` cancelled `cover_gen_cancel` but not `import_cancel`. Added `import_cancel` cancellation + `importing = false; imported_count = 0;` in `clear_all_data`, and gated `import_paths` event application, saves, and toasts on `Arc::ptr_eq(active, &cancel_ui)` and `!cancel_ui.load(Ordering::Relaxed)`.
- **`AUDIT-002` (`src/app/reader_controller.rs`):** `sync_reader` evicted pages inside `keep` via `plan_eviction_with_keep` and immediately re-populated `wanted_scratch` with all `keep` pages. Added stack-only cumulative CPU/GPU byte tracking (`try_push_wanted`) against `system_memory_budget()` and `reader_vram_budget()` so visible pages are always admitted first and excess prefetch pages are omitted.
- **`AUDIT-015` (`src/app/reader_controller.rs`):** `page_decoded` and `pages_listed` called `library.get_mut(&book_id)` before checking whether dimensions/page count changed, bumping `mutation_seq` on every decode; `page_decoded` also omitted `save_library_debounced`. Checked `library.get(&book_id)` immutably first and called `save_library_debounced(cx)` only when `page_dimensions` changes.

---

## 3. Before / After Wayland Idle CPU Measurement (`AUDIT-001`)

Measured on live Wayland (`wayland-0`) with `target/release/yomu` in isolated temporary `YOMU_DATA_DIR` / `XDG_CONFIG_HOME`:

| Scenario | Before (`b5a740d`) | After Wave 1 | Delta |
|---|---|---|---|
| `EMPTY_LIB` (idle 3s) | `173,632 kB` RSS, **0 CPU ticks / 3s** | `173,520 kB` RSS, **0 CPU ticks / 3s** | Unchanged (0% idle CPU) |
| `CBZ_OPEN` (1 book, idle 3s) | `174,884 kB` RSS, **62 CPU ticks / 3s** (~20.7% 1-core CPU) | `176,044 kB` RSS, **1 CPU tick / 3s** | **-98.4% idle CPU ticks** |

---

## 4. Full Validation Matrix (`devenv shell`)

| Command | Result | Details |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | **PASS (exit 0)** | Clean |
| `devenv shell cargo check --all-targets` | **PASS (exit 0)** | Clean |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS (exit 0)** | Zero warnings |
| `devenv shell cargo test --all-targets` | **PASS (exit 0)** | **537 active tests passed** (226 lib + 311 bin), 0 failed, 20 ignored (557 total) |
| `devenv shell cargo build --release` | **PASS (exit 0)** | Built in 2m 22s |
| `devenv shell cargo test -p gpui-fast-wgpu` | **FAIL (exit 101)** | Pre-existing upstream missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |

---

## 5. Independent Review & Remaining Risks

- **Independent Review Verdict:** All 6 fixes (`AUDIT-001`, `AUDIT-006`, `AUDIT-007`, `AUDIT-004`, `AUDIT-002`, `AUDIT-015`) were **APPROVED** by an independent reviewer.
- **Remaining Note:** `test_book_and_folder_cards_and_rows_construct_without_skeleton` verifies element construction without `Skeleton`, while the absence of the idle render loop was verified empirically via the Wayland release CPU measurement above (`62 -> 1` CPU ticks / 3s).
- **Not Completed in Wave 1:** Waves 2–5 (`AUDIT-003`, `AUDIT-005`, `AUDIT-008`–`AUDIT-014`, `AUDIT-016`–`AUDIT-084`) remain scheduled in [REMEDIATION_ROADMAP.md](REMEDIATION_ROADMAP.md).
