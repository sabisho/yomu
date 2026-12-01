# Phase 3 Implementation Report — Logic Deduplication & Architecture Cleanup

**Date:** 2026-11-30  
**Scope:** Phase 3 of [CONSOLIDATION_IMPLEMENTATION_PLAN.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/CONSOLIDATION_IMPLEMENTATION_PLAN.md) (`DUP-01`–`DUP-08`, `ARCH-03`, `ARCH-04`).

---

## 1. Findings Addressed & Canonical Implementations

| ID | Original Duplication / Issue | Canonical Implementation | Files / Call Sites Migrated |
|---|---|---|---|
| `DUP-01` | Subtitle & badge formatting duplicated between `Cached*Meta` and 4 render functions (plus `"1 volumes"` bug in list rows) | `format_book_grid_subtitle`, `format_book_list_subtitle`, `format_book_page_badge`, `format_book_progress_pct`, `format_folder_card_subtitle`, `format_folder_list_subtitle` | [src/ui/library_view.rs](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs) |
| `DUP-02` | Group + `PreparedQuery` filtering duplicated in `current_view_order_shared` and `render_all_manga_view` | `Yomu::filtered_books_in_current_view(&self, query)` | [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs), [src/app/views/library.rs](file:///home/sabisho/Projects/yomu/src/app/views/library.rs) |
| `DUP-03` | Async cover-size scan & `CoverSizeState` update duplicated 3 times | `Yomu::spawn_cover_size_task` | [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs), [src/app/import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs) |
| `DUP-04` | Debounced save timer/seq state machine duplicated for `library` and `progress` | `Yomu::advance_debounce` | [src/app/persistence.rs](file:///home/sabisho/Projects/yomu/src/app/persistence.rs) |
| `DUP-05` | `PageSpreadOverride` cycling match duplicated in `keybindings.rs` | `PageSpreadOverride::next(self)` | [src/library.rs](file:///home/sabisho/Projects/yomu/src/library.rs), [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs) |
| `DUP-06` | Single-book and bulk mark-read / mark-unread loops duplicated in `actions.rs` | `Yomu::mark_books_read`, `Yomu::mark_books_unread_with_toast`, `Yomu::apply_book_progress_batch` | [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs) |
| `DUP-07` | Separate shortcut tables in `overlays.rs` and `settings_view.rs` | `overlays::app_shortcuts(vim_mode)` | [src/ui/overlays.rs](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs), [src/ui/settings_view.rs](file:///home/sabisho/Projects/yomu/src/ui/settings_view.rs) |
| `DUP-08` | Manual `is_finished() / opened` status branching in `details.rs` and `library_view.rs` | `book.status()` (`ReadStatus`) | [src/ui/details.rs](file:///home/sabisho/Projects/yomu/src/ui/details.rs), [src/ui/library_view.rs](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs) |
| `ARCH-03` | Dead/unconsumed state (`theme_status`, `importing_title`) | Removed `Yomu::theme_status` and `Yomu::importing_title`; retained `toast` & `menu::Item::danger` (see Section 3) | [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs), [src/app/import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs), [src/app/theme_controller.rs](file:///home/sabisho/Projects/yomu/src/app/theme_controller.rs), [src/app/persistence.rs](file:///home/sabisho/Projects/yomu/src/app/persistence.rs) |
| `ARCH-04` | Synchronous `path.exists()` on UI thread in `build_book_context_menu` and `RevealFile` | Offloaded to `cx.background_executor()` backed by `Yomu::missing_book_ids` cache | [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs), [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs) |

---

## 2. Behaviour Preserved & Tests Added

- **Preserved:** All sorting/filtering/grouping semantics, debounced save ordering (`AUTOSAVE_DEBOUNCE` / `AUTOSAVE_MAX_DELAY`), cancellation token identity guards, reader spread override cycling, toast messages, and keyboard shortcuts.
- **Tests Added / Modified:**
  - Added `tests::phase3_consolidation_helpers_and_async_reveal` in [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs#L11451-L11497) covering `PageSpreadOverride::next()`, `format_folder_card_subtitle`/`format_folder_list_subtitle` singularization, and async `RevealFile` missing-file detection.
  - Updated `app::persistence::tests::test_import_cancellation_token_identity_guard` in [src/app/persistence.rs](file:///home/sabisho/Projects/yomu/src/app/persistence.rs) after removing `importing_title`.

---

## 3. Justified Exceptions & Remaining Items

- **`Yomu::toast` (Retained):** Actively inspected by headless UI tests (`src/tests.rs`, `src/app/reader_controller.rs`, `src/app/persistence.rs`) where `Root` is not mounted for `window.push_notification`.
- **`menu::Item::danger` (Retained):** Computed and tested in `src/menu.rs`; `PopupMenuItem` in GPUI Kit 0.11.0 does not expose a `.danger()` or `.text_color()` API.
- **Genres in Continue Reading vs Details (`DUP-08`):** Continue Reading hero intentionally shows `[series]` only, while Details shows `[series/"Manga", kind_str]`.
- **`ARCH-01` (Deferred):** `Yomu::overlay` remains synchronized with GPUI Kit's `Dialog` stack for synchronous key routing (`on_overlay_key`).

---

## 4. Validation Results

All validation commands were executed in `devenv shell` after the final edit and exited with **code 0**:

- `devenv shell cargo fmt --all -- --check` — **PASS** (exit 0)
- `devenv shell cargo check --all-targets` — **PASS** (exit 0)
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **PASS** (exit 0)
- `devenv shell cargo test --all-targets` — **PASS** (exit 0):
  - `src/lib.rs` unit tests: **223 passed, 0 failed, 16 ignored** (perf benchmarks)
  - `src/main.rs` binary/UI tests: **285 passed, 0 failed**
  - **Total active tests passing:** **508**
