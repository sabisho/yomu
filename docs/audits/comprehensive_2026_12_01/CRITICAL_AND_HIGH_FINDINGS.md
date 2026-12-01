# Yomu — Critical and High-Severity Findings

All **22 Critical (1) and High (21)** findings below were independently verified against `HEAD` (`b5a740d`) in Phase 4.

---

## Critical Findings

### AUDIT-001 — Infinite 60–240 Hz Idle Render Loop via `Skeleton::new()` **[FIXED — Wave 1]**
- **Severity:** CRITICAL | **Confidence:** CONFIRMED (Source + Live Wayland CPU Measurement)
- **Subsystem:** UI Presentation (`src/ui/library_view.rs`, `vendor/gpui-component/src/skeleton.rs`, `src/main.rs`)
- **Locations:** `vendor/gpui-component/src/skeleton.rs:37-58`, `src/ui/library_view.rs:635, 829, 936, 1112`, `src/main.rs:1164`
- **Symbol:** `Skeleton::render`, `render_book_card`, `render_book_list_row`, `render_folder_card`, `render_folder_list_row`
- **Description:** `Skeleton::render` unconditionally attaches `.with_animation("skeleton", Animation::new(Duration::from_secs(2)).repeat()...)`. `library_view.rs` renders `Skeleton::new()` unconditionally as a sibling behind `img(...)` on every visible book card, book list row, folder card, and folder list row, while `src/main.rs:1164` sets `cx.set_reduce_motion(false)`.
- **Why Problematic:** GPUI requests a new animation frame on every vsync forever whenever the Library view contains >= 1 item, even when all covers are cached and the user is idle.
- **Reproduction:** Launch `./target/release/yomu` on Wayland with 1 book in the library and leave idle for 3 seconds.
- **Expected vs Actual:** Expected `0` CPU ticks/3s idle (matching `EMPTY_LIB: 0 ticks`); actual `CBZ_OPEN: 62 CPU ticks/3s (~20.7% single-core CPU)`.
- **User Impact:** Continuous idle CPU/GPU wakeups, fan noise, and laptop battery drain.
- **Root Cause:** `Skeleton` is an always-animating widget used as a permanent background layer behind loaded `img(...)` covers.
- **Recommended Minimal Solution:** Replace `Skeleton::new()` in `src/ui/library_view.rs:635, 829, 936, 1112` with a static `div().bg(with_alpha(colors.surface, 0.5))` (or `img(...).with_loading(...)` only while loading).
- **Required Regression Tests:** UI test asserting no repeating animation frames are scheduled in steady-state Library view, plus idle CPU verification on Wayland.

---

## High Findings

### AUDIT-002 — Infinite Decode/Evict Thrashing Loop in `sync_reader` **[FIXED — Wave 1]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Reader Page Cache & Prefetch (`src/app/reader_controller.rs`, `src/pagecache.rs`)
- **Locations:** `src/app/reader_controller.rs:1463-1479, 1544-1578, 1622-1658, 1700-1723`, `src/pagecache.rs:542-577`
- **Symbol:** `Yomu::sync_reader`, `pagecache::plan_eviction_with_keep`
- **Description:** `sync_reader` evicts pages *inside* `keep` when estimated GPU VRAM exceeds `reader_vram_budget()` (`[384, 768] MiB`) or CPU bytes exceed `system_memory_budget()`. Immediately afterward, `wanted_scratch` is unconditionally populated with all pages in `keep` / `prefetch_order`, and `needs_dispatch` re-requests the just-evicted pages.
- **Why Problematic:** `page_decoded` re-inserts the page and calls `cx.notify()`, changing `sync_key` (`images_len` / `pending_len`) and triggering eviction + re-dispatch in an infinite loop.
- **Reproduction:** Open high-res 4K/6K scans (Tier 4096 ~61 MiB, Tier 6144 ~134 MiB estimated GPU bytes) or zoom out in continuous mode so `keep` exceeds `reader_vram_budget()`.
- **Expected vs Actual:** Expected prefetch dispatch stops once budget is reached; actual infinite decode/upload/evict churn.
- **User Impact:** Sustained 100% background CPU/disk/GPU churn and UI stutter.
- **Root Cause:** `wanted_scratch` construction ignores `reader_vram_budget()` and `system_memory_budget()`.
- **Recommended Minimal Solution:** Track cumulative retained + in-flight estimated GPU and CPU bytes while building `wanted_scratch` (always admitting the active page/spread first) and skip non-visible prefetch pages that would exceed either budget.
- **Required Regression Tests:** Test in `reader_controller.rs` where `keep` exceeds `reader_vram_budget()`, asserting evicted prefetch pages are not re-queued into `pending`.

### AUDIT-003 — Continuous Mode `arrive` Stuck at `off.1 = 0.0` When `orig_sizes[page]` Is `None` **[FIXED — Wave 2]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Reader Continuous Mode (`src/app/reader_controller.rs`, `src/ui/reader_state.rs`)
- **Locations:** `src/app/reader_controller.rs:1416-1432, 1869-1878`, `src/ui/reader_state.rs:536-555`
- **Symbol:** `Yomu::sync_reader`, `Reader::settle`, `Yomu::page_decoded`
- **Description:** Opening a book at `page > 0` in continuous mode while `orig_sizes[page]` is `None` leaves `reader.arrive = Some(Arrive::Start)` and `reader.off.1 = 0.0`. `sync_reader` then computes `keep` from `continuous_visible_range(0.0, vp.height, &vp)`, requesting pages `0..` instead of `reader.page`.
- **Why Problematic:** If probing is slow, cancelled, or fails for `reader.page`, `reader.page` is never decoded, `target_ready` stays `false`, and the reader stays stuck at page 0. Even when probing succeeds, decode slots and `RarSession` seeks are wasted on pages `0..`.
- **Reproduction:** Open a multi-chapter CBR/unprobed CBZ at page 50 with `continuous = true`.
- **Expected vs Actual:** Expected `sync_reader` prioritizes `reader.page` while `arrive.is_some()`; actual requests pages around `y = 0.0`.
- **User Impact:** Stalled book-open jump or unnecessary RAR rewind latency.
- **Root Cause:** `sync_reader` uses `reader.off.1` before `arrive` has positioned `off.1` at `reader.page`.
- **Recommended Minimal Solution:** When `reader.continuous && reader.arrive.is_some()`, center `keep` around `reader.page` and guard `page_decoded`'s scroll-offset compensation (`line 1869`) with `reader.arrive.is_none()`.
- **Required Regression Tests:** Open continuous `Reader` at `page = 10` with `orig_sizes = vec![None; 20]`, assert `sync_reader` dispatches page `10` and completes `arrive`.

### AUDIT-004 — `clear_all_data` ("Reset Everything") Does Not Cancel Active Import **[FIXED — Wave 1]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Import / Data Reset (`src/app/import.rs`)
- **Locations:** `src/app/import.rs:120-176, 211-377`
- **Symbol:** `Yomu::clear_all_data`, `Yomu::import_paths`
- **Description:** `clear_all_data` cancels `self.cover_gen_cancel`, wipes `self.library` and `self.progress`, and spawns `dirs.clear_covers()`, but never cancels `self.import_cancel` or resets `self.importing`.
- **Why Problematic:** Active `import_paths` workers continue writing covers into `covers/` concurrently with `clear_covers()` and adding `ImportEvent::Book` items back into the wiped `self.library`.
- **Reproduction:** Start importing a large folder, then immediately trigger Settings -> Reset All Data (`clear_all_data`).
- **Expected vs Actual:** Expected reset cancels active imports and leaves library empty; actual late books reappear and race with `remove_dir_all`.
- **User Impact:** Partial books remain after "Reset Everything" and cover writes can fail.
- **Root Cause:** Missing `import_cancel` cancellation in `clear_all_data`.
- **Recommended Minimal Solution:** Set `import_cancel` to `true`, clear `self.importing = false; self.imported_count = 0;` in `clear_all_data`, and check `Arc::ptr_eq` in `import_paths`.
- **Required Regression Tests:** Start `import_paths`, call `clear_all_data` mid-import, `run_until_parked()`, assert `library.books().is_empty()`.

### AUDIT-005 — `RarSession::drop` Calls `handle.join()` Synchronously on UI Thread **[FIXED — Wave 2]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** CBR/RAR Lifecycle (`src/archive.rs`, `src/app/reader_controller.rs`)
- **Locations:** `src/archive.rs:605-612`, `src/app/reader_controller.rs:302-318`
- **Symbol:** `RarSession::drop`, `Yomu::cleanup_current_reader`
- **Description:** `cleanup_current_reader` drops `Reader` (and `Option<Arc<RarSession>>`) on the UI thread. When `Reader` holds the last strong `Arc`, `RarSession::drop` calls `handle.join()`, blocking until the worker thread finishes any active C++ `unrar` FFI call.
- **Why Problematic:** Closing or switching away from a large/solid CBR archive stalls the UI thread.
- **Reproduction:** Open a solid CBR archive, trigger a seek/decode, and press `Esc` immediately.
- **Expected vs Actual:** Expected non-blocking UI close; actual UI thread blocks on `JoinHandle::join()`.
- **User Impact:** UI freeze/stutter when closing or switching CBR books.
- **Root Cause:** Blocking `handle.join()` inside `Drop` of an `Arc`-shared handle dropped on the UI thread.
- **Recommended Minimal Solution:** Offload `reader.rar_session` drop to `cx.background_executor()` in `cleanup_current_reader` (or detach worker after setting `cancelled` and dropping `sender`).
- **Required Regression Tests:** Verify `cleanup_current_reader` does not block when `rar_worker_loop` is busy.

### AUDIT-006 — Startup `Library::load_metadata` Failure + `harvest_from_library` Wipes `progress.json` **[FIXED — Wave 1]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Persistence & Recovery (`src/app/state.rs`, `src/app/persistence.rs`, `src/progress.rs`)
- **Locations:** `src/app/state.rs:273-281`, `src/app/persistence.rs:37-41, 225-229`, `src/progress.rs:176-203, 376`
- **Symbol:** `Yomu::with_dirs`, `Yomu::save_library`, `ProgressStore::harvest_from_library`
- **Description:** If `Library::load_metadata` fails on startup (e.g., `UnsupportedVersion` or transient `IoError`), `Yomu::with_dirs` falls back to `Library::default()` (0 books), while `ProgressStore` loads `progress.json` cleanly (`verified_on_disk = true`). Any subsequent `save_library` / `save_library_debounced` calls `self.progress.harvest_from_library(&self.library)`, which prunes all progress entries absent from the empty fallback library and overwrites `progress.json`.
- **Why Problematic:** Even though `Library::save` protects `library.json` via `verified_on_disk`, `progress.json` is silently wiped.
- **Reproduction:** Put `version: 99` in `library.json` alongside a valid `progress.json`, launch Yomu, change any setting, and quit.
- **Expected vs Actual:** Expected `progress.json` preserved when `library.json` failed to load; actual all reading progress overwritten with `{}`.
- **User Impact:** Permanent loss of reading progress across the entire library.
- **Root Cause:** `Yomu` does not track `library_load_failed` to suppress `harvest_from_library` pruning.
- **Recommended Minimal Solution:** Track `library_load_failed: bool` in `Yomu` and skip `harvest_from_library` while it is `true`.
- **Required Regression Tests:** Startup with `UnsupportedVersion` `library.json` + populated `progress.json`, save settings, assert `progress.json` retains all entries.

### AUDIT-007 — Footer `window.close_dialog(cx)` Skips `Dialog::on_close`, Soft-Locking Input **[FIXED — Wave 1]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** GPUI Dialog Lifecycle (`src/app/actions.rs`, `vendor/gpui-component/src/root.rs`)
- **Locations:** `src/app/actions.rs:269-273, 566-570, 617-622`, `vendor/gpui-component/src/root.rs:464-470`
- **Symbol:** `Yomu::open_series_dialog`, `Yomu::open_properties_dialog`, `Yomu::open_help_dialog`
- **Description:** Footer buttons `series-cancel`, `properties-close`, and `help-close` call `window.close_dialog(cx)` directly. In `gpui-component`, `WindowState::close_dialog` removes the dialog without invoking `Dialog::on_close`, leaving `Yomu.overlay` as `Some(...)`.
- **Why Problematic:** `Yomu::on_key` swallows all keys while `overlay.is_some()`, `shell.rs` blocks scroll/pinch, and `toggle_sidebar`/`open_settings_window`/`import_dialog` early-return.
- **Reproduction:** Open Help (`?`) or Properties, click the footer `Close` button, then try pressing arrow keys or scrolling.
- **Expected vs Actual:** Expected normal interaction resumes; actual input is soft-locked until `Esc` clears the invisible `Overlay`.
- **User Impact:** App appears frozen to keyboard/scroll after clicking Close/Cancel on dialogs.
- **Root Cause:** `window.close_dialog(cx)` bypasses `Dialog::on_close`.
- **Recommended Minimal Solution:** Call `yomu.update(cx, |this, cx| this.close_overlay_window(window, cx))` in those three `on_click` handlers.
- **Required Regression Tests:** Click `properties-close`, `help-close`, and `series-cancel` in `TestAppContext` and assert `overlay.is_none()`.

### AUDIT-008 — `MangaDetails` View Is Unreachable from Library, Hero, and Context Menus **[FIXED — Wave 3]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** UI Navigation (`src/app/views/continue_reading.rs`, `src/menu.rs`, `src/ui/details.rs`)
- **Locations:** `src/app/views/continue_reading.rs:278-285`, `src/menu.rs:59-119`, `src/ui/details.rs:42-414`
- **Symbol:** `Yomu::render_continue_reading_view`, `menu::book_menu`
- **Description:** `MainView::Details(id)` is only wired to clicking items in the 3-book "Up Next" queue on `ContinueReading`. No button, menu item, or shortcut opens `Details` from `AllManga`, the `ContinueReading` Hero card, or `book_menu`.
- **Why Problematic:** Synopsis, genres, writer/penciller/publisher/year metadata, and the Details progress card are unreachable for ~99% of books.
- **Recommended Minimal Solution:** Add `BookAction::Details` ("View Details") to `menu::book_menu` (and/or Hero click / `i` shortcut).
- **Required Regression Tests:** UI test verifying `BookAction::Details` opens `MainView::Details(id)` from `AllManga`.

### AUDIT-009 — Mouse-Clicking Toolbar Search Input Desyncs `search_active` & Steals Focus **[FIXED — Wave 3]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Toolbar Search / Focus (`src/app/state.rs`, `src/main.rs`, `src/app/keybindings.rs`)
- **Locations:** `src/app/state.rs:390-403`, `src/main.rs:999-1006`, `src/app/keybindings.rs:126-181`
- **Symbol:** `Yomu::with_dirs`, `Yomu::render`, `Yomu::on_library_key`
- **Description:** `search_input` subscribes to `Change`/`PressEnter` but not `Focus`/`Blur`. Clicking the search box leaves `search_active == false` (so `Escape` exits `open_group` instead of clearing search); conversely, if `search_active == true`, clicking inside the input bubbles to root `on_mouse_down` and calls `deactivate_search`, stealing focus.
- **Recommended Minimal Solution:** Subscribe to `InputEvent::Focus` and `InputEvent::Blur` on `search_input`, and avoid `deactivate_search` when the click targets the search input.
- **Required Regression Tests:** Click `main-search-input`, type query while `open_group.is_some()`, press `Esc`, assert query clears and `open_group` stays `Some`.

### AUDIT-010 — Modal Dialogs Pin Focus to Root `Yomu`, Breaking `Tab`, Auto-Confirming Destructive `Enter`, and Dropping Shortcuts on Click **[FIXED — Wave 3]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Dialogs / Focus / Accessibility (`src/app/actions.rs`, `src/main.rs`, `src/app/keybindings.rs`, `vendor/gpui-component/src/root.rs`)
- **Locations:** `src/app/actions.rs:532-537, 592-597, 648-653`, `src/main.rs:375-380`, `src/app/keybindings.rs:17-80`, `vendor/gpui-component/src/root.rs:334-340`
- **Symbol:** `Yomu::on_overlay_key`, `show_settings_dialog_on_window`, `show_confirm_alert_on_window`
- **Description:** (1) Non-input dialogs force focus to `yomu.focus_handle` on first render, preventing `Tab` traversal to dialog buttons. (2) `on_overlay_key` maps `"enter"` to `confirm_accept` for destructive `ConfirmAction`s (`ClearAllData`, `ResetSettings`, `RemoveBooks`). (3) Because `dialog-layer` is a sibling of `Yomu` in `Root`, clicking any control inside Settings/Properties/Help moves focus out of `Yomu`, causing `1`–`6`/`j`/`k`/`q`/`y`/`n` shortcuts to stop working.
- **Recommended Minimal Solution:** Do not auto-confirm destructive `ConfirmAction`s on `Enter`, and attach `.on_key_down` on dialog content roots to forward modal shortcuts to `on_overlay_key` while allowing `Tab` focus traversal.
- **Required Regression Tests:** Test `Enter` on `ConfirmAction::ClearAllData` does not wipe data; test `1`–`6`/`q` work after clicking inside `SettingsModal`.

### AUDIT-011 — Potential UB on Null `p1` & Dangling Stack Callback Pointers in `vendor/unrar` **[FIXED — Wave 2]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** `vendor/unrar` FFI (`vendor/unrar/src/open_archive.rs`)
- **Locations:** `vendor/unrar/src/open_archive.rs:504-510, 704-727, 738-745`
- **Symbol:** `Internal::<M>::callback`, `read_header`, `process_file_raw`
- **Description:** `UCM_PROCESSDATA` creates `&*slice_from_raw_parts(p1 as *const u8, len)` without checking `p1 != 0` (immediate UB in Rust even when `len == 0`); `UCM_CHANGEVOLUMEW` also omits `p1 != 0`. Additionally, `read_header` and `process_file_raw` register `&mut user_data` via `RARSetCallback` and return without clearing the callback, leaving a dangling stack pointer inside the C++ handle.
- **Recommended Minimal Solution:** Guard `p1 == 0` in `UCM_PROCESSDATA` and `UCM_CHANGEVOLUMEW`, and clear `RARSetCallback(handle, None, 0)` via an RAII guard before `user_data` leaves scope.
- **Required Regression Tests:** Unit test in `vendor/unrar` invoking callback with `p1 = 0, p2 = 0` and `p1 = 0, p2 = 16`.

### AUDIT-012 — Panic on NUL Bytes in Untrusted Paths at `vendor/unrar` FFI Boundary **[FIXED — Wave 2]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** `vendor/unrar` Path Marshaling (`vendor/unrar/src/pathed/`)
- **Locations:** `vendor/unrar/src/pathed/linux.rs:7-9`, `vendor/unrar/src/pathed/all.rs:7-9`
- **Symbol:** `pathed::construct`
- **Description:** `pathed::construct` calls `.unwrap()` / `.expect("Unexpected nul in path")` when converting `&Path` to `CString` / `WideCString`. Tampered `library.json` `Book.path` containing `\0` panics the worker or UI thread.
- **Recommended Minimal Solution:** Return `UnrarResult` from `pathed::construct` (or reject NUL-containing paths before `unrar::Archive::new`).
- **Required Regression Tests:** Test `Archive::new("/tmp/a\0b.cbr").open_for_listing()` returns `Err` instead of panicking.

### AUDIT-013 — Unbounded Archive Entry Count & `RarSession::known_positions` Exhaustion (DoS) **[FIXED — Wave 2]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Archive Enumeration (`src/archive.rs`)
- **Locations:** `src/archive.rs:206-242, 396, 834-853`
- **Symbol:** `list_zip_pages`, `list_rar_pages`, `rar_worker_loop`, `read_comic_info`
- **Description:** No upper bound exists on the number of entries in a ZIP Central Directory, RAR header stream, or `RarSession::known_positions`. A small crafted archive with millions of empty entries causes unbounded memory allocation and sorting DoS.
- **Recommended Minimal Solution:** Enforce a `MAX_ARCHIVE_ENTRIES` cap (e.g., `100_000`) in `list_zip_pages`, `list_rar_pages`, `read_comic_info`, and `known_positions`.
- **Required Regression Tests:** Test archive exceeding `MAX_ARCHIVE_ENTRIES` fails cleanly with an error.

### AUDIT-014 — `select_color_texture_format` Omits `RENDER_ATTACHMENT` Check Required by `MipmapGenerator` **[FIXED — Wave 4]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** GPU / OpenGL Fallback (`vendor/gpui-fast-wgpu/`)
- **Locations:** `vendor/gpui-fast-wgpu/src/wgpu_context.rs:701-724`, `vendor/gpui-fast-wgpu/src/wgpu_atlas.rs:238-254, 497-511`, `wgpu_renderer.rs:1118-1131`
- **Symbol:** `WgpuContext::select_color_texture_format`, `MipmapGenerator::new`, `WgpuAtlasTextures::push_texture`
- **Description:** `select_color_texture_format` checks only `TEXTURE_BINDING | COPY_DST`, and `MipmapGenerator::new` checks only format name (`Bgra8Unorm`/`Rgba8Unorm`) rather than `adapter.get_texture_format_features(format).allowed_usages.contains(RENDER_ATTACHMENT)`. On OpenGL/GLES fallback where `Bgra8Unorm` lacks `RENDER_ATTACHMENT`, standalone page textures trigger wgpu validation errors every frame and `WgpuRenderer::draw` panics after 10 errors.
- **Recommended Minimal Solution:** Gate `MipmapGenerator::new` on `allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT)` (or prefer `Rgba8Unorm` when `Bgra8Unorm` is not renderable).
- **Required Regression Tests:** Unit test verifying `MipmapGenerator` falls back to `None` when `RENDER_ATTACHMENT` is unsupported.

### AUDIT-015 — `page_decoded` Unconditionally Bumps `mutation_seq` and Never Persists Lazy CBR `page_dimensions` **[FIXED — Wave 1]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Reader Controller / Persistence (`src/app/reader_controller.rs`, `src/library.rs`)
- **Locations:** `src/app/reader_controller.rs:1879-1886`, `src/library.rs:1798-1802`, `src/app/persistence.rs:346-348`
- **Symbol:** `Yomu::page_decoded`, `Library::get_mut`
- **Description:** `page_decoded` calls `self.library.get_mut(&book_id)` before checking `book.page_dimensions.get(name.as_str()) != Some(&orig)`, bumping `mutation_seq` on every decode (invalidating all library caches and forcing `library.json` save on quit). Conversely, when a new dimension *is* inserted (e.g., lazy CBR pages), `save_library_debounced` is never called, so `request_quit` skips saving `library.json` if no other mutation occurred.
- **Recommended Minimal Solution:** Check `self.library.get(&book_id)` first; only call `get_mut`, `insert_page_dimension`, and `save_library_debounced(cx)` when the dimension is new/changed.
- **Required Regression Tests:** Assert `mutation_seq` is unchanged on already-probed `page_decoded`, and new dimensions are persisted on `request_quit`.

### AUDIT-016 — Batch Book Removal Is $O(M \cdot N)$ with $4M$ Synchronous `unlink` Syscalls on UI Thread **[FIXED — Wave 4]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Actions / Library (`src/app/actions.rs`, `src/library.rs`)
- **Locations:** `src/app/actions.rs:758-795`, `src/library.rs:1827-1837, 156-164`
- **Symbol:** `Yomu::remove_books_domain`, `Library::remove`, `DataDirs::remove_book_covers`
- **Description:** Deleting $M$ books loops calling `Library::remove`, which shifts `Vec<Book>` and rebuilds `index_by_id` from `idx..` ($O(M \cdot N)$) while executing 4 synchronous `fs::remove_file` calls per book on the UI thread.
- **Recommended Minimal Solution:** Add `Library::remove_batch` using `Vec::retain` + single `rebuild_index()`, and offload `remove_book_covers` to `cx.background_executor()`.
- **Required Regression Tests:** Batch removal test for 500+ books verifying index consistency and async cover cleanup.

### AUDIT-017 — `gpui-fast-wgpu` Unit & GPU Texture Lifecycle Tests Fail to Compile **[DEFERRED — Upstream Vendored Fixture]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Testing (`vendor/gpui-fast-wgpu/`)
- **Locations:** `vendor/gpui-fast-wgpu/src/fast/layers/tests.rs:123`, `rounded_clip_texture_tests.rs:7`
- **Description:** `cargo test -p gpui-fast-wgpu` fails with exit 101 due to missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs`, leaving all standalone page texture, pending mipmap, and device-loss tests unexecuted.
- **Recommended Minimal Solution:** Decouple or stub the missing fixture in a test harness so `wgpu_atlas` / `dynamic_textures` tests run in CI.

### AUDIT-018 — Custom Theme Hot-Reloading (`reload_custom_themes`) Has Zero Test Coverage **[FIXED — Wave 5]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Testing / Themes (`src/app/theme_controller.rs`, `src/ui/theme.rs`, `src/app/state.rs`)
- **Locations:** `src/app/theme_controller.rs:162-196`, `src/ui/theme.rs:340-346`, `src/app/state.rs:819-884`
- **Description:** `reload_custom_themes` and `load_custom_themes` carry `#[cfg_attr(test, allow(dead_code))]` with zero test callers; deleting or corrupting an active custom theme in `themes.toml` is untested.
- **Recommended Minimal Solution:** Add integration tests covering live `themes.toml` update, malformed TOML fallback, and active theme deletion.

### AUDIT-019 — `BoundedCoverCache::load`, Byte-Budget Eviction & `trim_for_reader` Untested **[FIXED — Wave 5]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Testing / Cover Cache (`src/ui/cover_cache.rs`, `src/tests.rs`)
- **Locations:** `src/ui/cover_cache.rs:125-272`, `src/tests.rs:7994-8022`
- **Description:** Existing test only calls `insert_item` with `bytes: 0`; `ImageCache::load`, `DEFAULT_COVER_CACHE_MAX_BYTES` (96 MiB) byte eviction, and `trim_for_reader` have zero test coverage.
- **Recommended Minimal Solution:** Add `#[gpui_kit::test]` tests exercising `load`, byte-budget eviction, and `trim_for_reader`.

### AUDIT-020 — Monolithic `Yomu` God Object (~108 Fields Across 13 `impl Yomu` Files) **[FIXED — Wave 5 (Incremental)]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Architecture (`src/app/state.rs`, `src/main.rs`, `src/app/*.rs`)
- **Locations:** `src/app/state.rs:151-262` and 13 `impl Yomu` files
- **Description:** `Yomu` exposes ~108 `pub(crate)` fields mutated directly across 13 files (including 800 lines in `src/main.rs`), making cross-cutting invariants hard to enforce.
- **Recommended Minimal Solution:** Group cohesive fields into plain `pub(crate)` sub-structs (`PersistenceCoordinator`, `NavState`, `ViewCaches`) and move `impl Yomu` blocks out of `src/main.rs`.

### AUDIT-021 — Inverted Tier Dependency: Domain Grouping/Sorting in Tier 2 & Duplicated in Tier 3 **[FIXED — Wave 5]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Architecture (`src/ui/library_view.rs`, `src/app/reader_controller.rs`)
- **Locations:** `src/ui/library_view.rs:330-564`, `src/app/reader_controller.rs:363-395`
- **Description:** `LibraryGroup`, `directory_groups`, `book_belongs_to_group`, and `sort_groups` live in Tier 2 (`src/ui/library_view.rs`) and are imported by Tier 3, while `step_volume` reimplements series/directory matching inline with drift (`eq_ignore_ascii_case` vs `to_lowercase()`).
- **Recommended Minimal Solution:** Move grouping and sorting helpers to Tier 1 (`src/library.rs`) and reuse them in `step_volume`.

### AUDIT-022 — `Reader` Session State Mislocated in Tier 2 (`src/ui/reader_state.rs`) **[PARTIALLY FIXED — Wave 5]**
- **Severity:** HIGH | **Confidence:** CONFIRMED
- **Subsystem:** Architecture (`src/ui/reader_state.rs`, `src/app/reader_controller.rs`)
- **Locations:** `src/ui/reader_state.rs:47-948`, `src/app/reader_controller.rs:32-2027`
- **Description:** Mutable reader session state (`RarSession`, decode `pending`/`failed`, `SpreadPlan`, `Vim`, `KineticScroll`) lives in Tier 2 (`src/ui/reader_state.rs`) instead of Tier 3 (`src/app/`), violating `src/ui/AGENTS.md`'s Pure Props boundary.
- **Recommended Minimal Solution:** Relocate `reader_state.rs` from `src/ui/` to `src/app/`.
