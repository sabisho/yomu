# Yomu — Logic Duplication Audit

**Audit Date:** 2026-11-30  
**Scope:** Complete Rust codebase (`src/*.rs`, `src/ui/*.rs`, `src/app/*.rs`).

---

## Confirmed Logic Duplications

### `DUP-01` (Medium) — Book & Folder Subtitle Formatting Duplicated Across `CachedBookMeta`/`CachedFolderMeta` and Render Functions
- **Locations:**
  - `src/ui/library_view.rs:124-158` (`CachedBookMeta::from_book`) vs `src/ui/library_view.rs:547-558` (`render_book_card`) and `src/ui/library_view.rs:703-709` (`render_book_list_row`)
  - `src/ui/library_view.rs:174-191` (`CachedFolderMeta::new`) vs `src/ui/library_view.rs:854-860` (`render_folder_card`) and `src/ui/library_view.rs:1003-1005` (`render_folder_list_row`)
- **Details:** Both `Cached*Meta` constructors and the `unwrap_or_else` fallbacks in the four render functions duplicate the exact same string-formatting rules (`"{series} · {total} pages"`, `"Page {current} of {total}"`, `"{count} volume(s) · Series"`, `"{count} volumes · Series folder"`). Notice also that `CachedFolderMeta` pluralizes `"volume"`/`"volumes"` for cards, while list rows hardcode `"volumes"` even when `count == 1`.
- **Canonical Owner:** Pure helper functions in `src/ui/library_view.rs` (e.g. `format_book_grid_subtitle`, `format_book_list_subtitle`, `format_folder_subtitle`) called by both `Cached*Meta` and fallback paths.

### `DUP-02` (High) — Group + Search Query Filtering Duplicated Between `current_view_order_shared` and `render_all_manga_view`
- **Locations:**
  - `src/main.rs:419-453` (`Yomu::current_view_order_shared`)
  - `src/app/views/library.rs:401-430` (`Yomu::render_all_manga_view`)
- **Details:** Both functions independently call `self.get_sorted_books()`, construct `PreparedQuery::new(query)`, check `open_group`, scan `book_belongs_to_group`, track `group_exists`, and fall back to all sorted books if the group no longer exists.
- **Canonical Owner:** `Yomu::filtered_books_in_current_view(&self, query: &str) -> (Vec<&Book>, usize)` in `src/app/state.rs` (or `src/main.rs`), returning the filtered slice and `group_count` for both callers.

### `DUP-03` (Medium) — Async Cover Cache Size Scan & `CoverSizeState` Update Duplicated 3 Times
- **Locations:**
  - `src/app/state.rs:875-910` (`Yomu::refresh_cover_cache_size`)
  - `src/app/import.rs:104-133` (`Yomu::clear_thumbnail_cache`)
  - `src/app/import.rs:198-226` (`Yomu::clear_all_data`)
- **Details:** All three methods increment `self.cover_size.seq`, set `scanning = true`, spawn a background task calling `dirs.try_cache_size_bytes()`, check `this.cover_size.seq == seq && !this.is_quitting`, and run the exact same `match result { Ok(bytes) => ..., Err(err) => ... }` block.
- **Canonical Owner:** A shared helper `Yomu::spawn_cover_cache_task(&mut self, work: impl FnOnce(&DataDirs) -> Result<u64> + Send + 'static, cx: &mut Context<Self>)` in `src/app/import.rs` or `src/app/state.rs`.

### `DUP-04` (Medium) — Debounced Save State Machine Duplicated for `library` and `progress`
- **Locations:**
  - `src/app/persistence.rs:33-47, 121-154, 203-239` (`save_library`, `save_library_debounced`, `save_progress`, `save_progress_debounced`)
  - `src/app/persistence.rs:157-194` (`flush_progress_background`) vs `src/app/persistence.rs:246-302` (`flush_save_background`)
- **Details:** `save_library_debounced` and `save_progress_debounced` implement identical `AUTOSAVE_DEBOUNCE` / `AUTOSAVE_MAX_DELAY` timer coalescing with separate `save_pending` / `progress_save_pending`, `save_seq` / `progress_seq`, `save_pending_since` / `progress_save_pending_since` fields. (Note: `request_quit` also duplicates the `mutation_seq` and `exists()` guard logic from `flush_save_background`.)
- **Assessment:** A small `DebounceState` struct in `src/app/persistence.rs` can encapsulate the timer/seq/pending fields cleanly without over-abstracting the distinct `Library` vs `ProgressStore` serialization paths.

### `DUP-05` (Medium) — Spread Override Cycling Duplicated in `keybindings.rs`
- **Locations:**
  - `src/app/keybindings.rs:275-291` (non-Vim `"s"` handler)
  - `src/app/keybindings.rs:440-456` (`Action::CycleSpreadOverride` in `apply`)
- **Details:** Both blocks match `PageSpreadOverride::{Auto -> ForceSpread -> ForceSingle -> Auto}` identically.
- **Canonical Owner:** `PageSpreadOverride::next(self) -> Self` on `PageSpreadOverride` in `src/library.rs` (matching `FitMode::next` and `PageLayout::toggle`), or routing non-Vim `"s"` to `self.apply(Action::CycleSpreadOverride, ...)`.

### `DUP-06` (Low) — Mark-Read / Mark-Unread Book Loops & Toast Formatting Duplicated in `actions.rs`
- **Locations:**
  - `src/app/actions.rs:321-356` (`BookAction::MarkRead` bulk) vs `src/app/actions.rs:461-470` (`perform_book_action` single)
  - `src/app/actions.rs:358-396` (`BookAction::MarkUnread` bulk) vs `src/app/actions.rs:471-485` (`perform_book_action` single) vs `src/app/actions.rs:775-803` (`mark_books_unread`)
- **Details:** Single-book and bulk paths mutate `book` + `self.progress.set(...)` + `save_progress` + `save_library` + `show_toast` independently.

### `DUP-07` (Medium) — Shortcut Documentation Lists Diverge Between `overlays.rs` and `settings_view.rs`
- **Locations:**
  - `src/ui/overlays.rs:114-150` (`HELP`)
  - `src/ui/settings_view.rs:662-755` (`render_tab_shortcuts`)
- **Details:** Two separate hardcoded shortcut tables with overlapping but inconsistent entries (`BEH-03`).
- **Canonical Owner:** A single shared shortcut metadata table (e.g., in `src/ui/overlays.rs` or `src/ui/components.rs`) parameterized by `vim_mode` and OS.

### `DUP-08` (Low) — Empty-State & Genre-Tag Construction Minor Divergences
- **Locations:**
  - `src/ui/details.rs:71-75` (`genres = [series, kind_str]` or `["Manga", kind_str]`) vs `src/app/views/continue_reading.rs:182-186` (`genres = [series]` or `[]`)
  - `src/ui/details.rs:56-62` (`status_str`) vs `src/ui/library_view.rs:751-757` (`Completed` / `Reading` / `Unread` tags) vs `src/library.rs` (`ReadStatus`)
- **Canonical Owner:** Use `book.status()` (`ReadStatus`) consistently rather than re-deriving `is_finished() / opened` checks in UI modules.
