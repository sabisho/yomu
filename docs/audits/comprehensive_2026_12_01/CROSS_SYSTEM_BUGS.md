# Yomu — Cross-System Bugs & Interaction Analysis (Phase 2)

This report documents defects that emerge only from interactions across multiple subsystems, evaluated across all 10 required Phase 2 interaction scenarios.

---

## 1. Import + Cancellation + Application Shutdown
- **Interaction:** `import_paths` (`src/app/import.rs`) + `clear_all_data` + `request_quit` (`src/app/persistence.rs`) + `DataDirs::clear_covers` (`src/library.rs`).
- **Cross-System Defects:**
  - **`AUDIT-004` (HIGH):** `clear_all_data` cancels `cover_gen_cancel` and wipes `library`/`progress`/`covers/`, but forgets `import_cancel`. Active `import_paths` workers race with `clear_covers()` and re-insert `ImportEvent::Book` items into the reset library.
  - **`AUDIT-026` (MEDIUM):** `set_thumbnail_size`, `clear_thumbnail_cache`, and `clear_all_data` use non-blocking `AtomicBool` cancellation without a background `covers_dir` mutex, allowing overlapping `clear_covers()` and `ensure_covers_for_jobs_cancellable()` tasks to race on `remove_dir_all` / `create_dir_all`.
  - **`AUDIT-064` (LOW):** Cancelling `import_paths` exits the receiver loop without draining already-sent `ImportEvent::Book` items, orphaning their written cover JPEGs on disk.
  - **`AUDIT-062` (LOW):** `request_quit` does not wait for detached `import_paths` OS threads, risking leftover `cover.tmp.*` files.

## 2. Image Decoding + Rapid Navigation + Cache Eviction
- **Interaction:** `Yomu::sync_reader` (`src/app/reader_controller.rs`) + `pagecache::plan_eviction_with_keep` (`src/pagecache.rs`) + `Reader::settle` (`src/ui/reader_state.rs`) + `Library::get_mut` (`src/library.rs`).
- **Cross-System Defects:**
  - **`AUDIT-002` (HIGH):** Eviction (`plan_eviction_with_keep`) enforces `reader_vram_budget()` / `system_memory_budget()` on `reader.images`, while `wanted_scratch` unconditionally re-requests all `keep` pages. Combined with `sync_key` tracking `images_len`/`pending_len`, this creates an infinite decode/upload/evict loop.
  - **`AUDIT-003` (HIGH):** `Reader::settle` keeps `off.1 = 0.0` while `arrive` waits for `orig_sizes[page]`, while `sync_reader` computes `keep` from `off.1` (requesting pages `0..` instead of `reader.page`), and `page_decoded` can shift `off.1` before `arrive` finishes.
  - **`AUDIT-015` (HIGH):** `page_decoded` calls `library.get_mut` unconditionally (bumping `mutation_seq` and invalidating all 5 library view caches during reading) yet never calls `save_library_debounced` when new CBR dimensions are inserted.
  - **`AUDIT-024` (MEDIUM):** Changing `page_layout`, `first_page_is_cover`, `spread_ratio_threshold`, or `set_spread_override` updates `SpreadPlan` without bumping `ReaderSyncKey::layout_version`.

## 3. Library Scanning + Sorting + Filtering + Selection
- **Interaction:** `Yomu::selection` (`src/selection.rs`) + `search_query` + `LibraryRowCache` (`src/app/views/library.rs`) + `Yomu::step_volume` (`src/app/reader_controller.rs`).
- **Cross-System Defects:**
  - **`AUDIT-023` (MEDIUM):** Toolbar displays global `self.selection.len()`, while `selected_ids()` filters against `current_view_order_shared()` (which is scoped by `search_query` and `open_group`), causing bulk actions to no-op or act on a subset of the reported selection.
  - **`AUDIT-021` (HIGH):** Library grouping (`src/ui/library_view.rs`, `to_lowercase()`) and `step_volume` (`src/app/reader_controller.rs`, `eq_ignore_ascii_case()`) use divergent series-matching logic.
  - **`AUDIT-025` (MEDIUM):** Context menu `"Open Series"` passes `"series:<name>"` to `enter_group`, which assumes a filesystem path (`rsplit(['/', '\\'])`).

## 4. Persistence + Bulk Removal + Unexpected Termination
- **Interaction:** `Library::load_metadata` (`src/library.rs`) + `ProgressStore` (`src/progress.rs`) + `Yomu::save_library` (`src/app/persistence.rs`) + `remove_books_domain` (`src/app/actions.rs`).
- **Cross-System Defects:**
  - **`AUDIT-006` (HIGH):** When `library.json` fails to load at startup (`UnsupportedVersion` or `IoError`), `Yomu` falls back to empty `Library::default()` while `ProgressStore` loads `progress.json` with `verified_on_disk = true`. Any subsequent `save_library` runs `harvest_from_library(&self.library)`, wiping `progress.json`.
  - **`AUDIT-016` (HIGH):** `remove_books_domain` loops `Library::remove` ($O(M \cdot N)$) with $4M$ synchronous `unlink` calls on the UI thread, and **`AUDIT-063` (LOW)** leaves removed covers in `BoundedCoverCache`.

## 5. Reader Gestures + Keyboard Input + Focus Changes
- **Interaction:** `Root` `dialog-layer` (`vendor/gpui-component/src/root.rs`) + `Yomu.overlay` (`src/app/actions.rs`) + `on_key` / `on_overlay_key` (`src/app/keybindings.rs`) + `main-search-input` (`src/app/state.rs`).
- **Cross-System Defects:**
  - **`AUDIT-007` (HIGH):** Footer Close/Cancel buttons call `window.close_dialog(cx)` directly, bypassing `Dialog::on_close` and leaving `Yomu.overlay` `Some(...)`, soft-locking keyboard/scroll/pinch/modals.
  - **`AUDIT-010` (HIGH):** `dialog-layer` is a sibling of `Yomu` in `Root`; pinning initial focus to `Yomu` breaks `Tab` and auto-confirms destructive `Enter`, while clicking inside the dialog moves focus to `dialog-layer` and breaks `on_overlay_key` (`1`–`6`/`j`/`k`/`q`/`y`/`n`).
  - **`AUDIT-009` (HIGH):** Clicking `main-search-input` desyncs `search_active`, causing `Esc` to exit `open_group` and root `on_mouse_down` to steal focus.

## 6. GPU Texture Lifetime + Asynchronous Decoding + Idle Rendering
- **Interaction:** `Skeleton::new()` (`vendor/gpui-component`) + `cx.set_reduce_motion(false)` (`src/main.rs`) + `WgpuAtlas` (`vendor/gpui-fast-wgpu`).
- **Cross-System Defects:**
  - **`AUDIT-001` (CRITICAL):** `cx.set_reduce_motion(false)` + unconditional `Skeleton::new()` behind library cards/rows forces GPUI into a continuous 60–240 Hz idle render loop (~20.7% CPU on Wayland).
  - **`AUDIT-014` (HIGH):** `select_color_texture_format` + `MipmapGenerator::new` + `push_texture` mismatch on OpenGL/GLES fallback when `Bgra8Unorm` lacks `RENDER_ATTACHMENT`.
  - **`AUDIT-017` (HIGH):** Missing upstream fixture prevents `gpui-fast-wgpu` texture lifecycle tests from compiling.

## 7. Window Resizing + Rendering + Scroll State
- **Interaction:** `LibraryRowCache` (`src/app/views/library.rs`) + `on_library_pinch` (`src/main.rs`) + `SettingsModal` / `Help` / `Details` / `Toolbar` (`src/ui/`).
- **Cross-System Defects:**
  - **`AUDIT-034` (MEDIUM):** Pinch-zooming or resizing window invalidates `LibraryRowCache` pixel geometry and forces a full `build_library_items` + sort/group rebuild every frame.
  - **`AUDIT-043`, `AUDIT-044`, `AUDIT-045`, `AUDIT-050`, `AUDIT-051`, `AUDIT-052` (MEDIUM):** Multiple views (`Toolbar`, `Reader` header, `Help` dialog, `Sidebar` collections, `Settings` dialog, `Details` `DescriptionList`) clip or overflow at `window_min_size` (`480×360`).
