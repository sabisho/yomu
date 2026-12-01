# Yomu — Prioritized Remediation Roadmap

All fixes must preserve `#![forbid(unsafe_code)]`, native GPUI Kit 0.11.0 APIs, offline-first operation, and pass the full `devenv shell` validation matrix.

---

## Wave 1 — Immediate Blockers & High-Impact User Fixes (Completed)

1. **`AUDIT-001` (CRITICAL) — FIXED:** Replaced `Skeleton::new()` in `src/ui/library_view.rs:635, 829, 936, 1112` with static `div().bg(with_alpha(colors.surface, 0.5))` (`test_book_and_folder_cards_and_rows_construct_without_skeleton`; Wayland `CBZ_OPEN` idle CPU dropped from `62` to `1` tick/3s).
2. **`AUDIT-007` (HIGH) — FIXED:** Routed `series-cancel`, `properties-close`, and `help-close` (`src/app/actions.rs`) through `close_overlay_window(window, cx)` (4 new `app::actions::tests` passing).
3. **`AUDIT-006` (HIGH) — FIXED:** Added `library_load_failed: bool` in `src/app/state.rs` and guarded `ProgressStore::harvest_from_library` in `src/app/persistence.rs` (3 new `app::persistence::tests` passing).
4. **`AUDIT-004` (HIGH) — FIXED:** Cancelled `self.import_cancel` in `Yomu::clear_all_data` and gated `import_paths` on `Arc::ptr_eq` (`src/app/import.rs`, 2 new `app::import::tests` passing).
5. **`AUDIT-015` (HIGH) — FIXED:** Checked `self.library.get(&book_id)` immutably before `get_mut` in `page_decoded` and `pages_listed`, and called `save_library_debounced(cx)` on new `page_dimensions` (`src/app/reader_controller.rs`, 2 new `app::reader_controller::tests` passing).

*(Note: `AUDIT-002` from Wave 2 was also completed in Wave 1: **`AUDIT-002` (HIGH) — FIXED** in `src/app/reader_controller.rs`, 1 new `app::reader_controller::tests` passing.)*

---

## Wave 2 — Reader Stability, Concurrency & Security Hardening (Completed for `002`, `003`, `005`, `011`, `012`, `013`)

6. **`AUDIT-002` (HIGH) — FIXED:** Enforced `reader_vram_budget()` / `system_memory_budget()` in `wanted_scratch` (`src/app/reader_controller.rs`, including Wave 2 continuous `ix == reader.page` tightening).
7. **`AUDIT-003` (HIGH) — FIXED:** Centered `keep` around `reader.page` while `reader.continuous && reader.arrive.is_some()`, and guarded `page_decoded` scroll-shift with `reader.arrive.is_none()` (`src/app/reader_controller.rs`).
8. **`AUDIT-005` (HIGH) — FIXED:** Offloaded `reader.rar_session` drop in `cleanup_current_reader` (`src/app/reader_controller.rs`) onto a `"rar-session-drop"` background thread.
9. **`AUDIT-011`, `AUDIT-012`, `AUDIT-013` (HIGH) — FIXED:**
   - Guarded `p1 == 0` in `vendor/unrar/src/open_archive.rs` (`UCM_PROCESSDATA`, `UCM_CHANGEVOLUMEW`) and cleared `RARSetCallback` via RAII `CallbackGuard`.
   - Returned `UnrarResult` on NUL bytes in `vendor/unrar/src/pathed/{linux.rs, all.rs}` and `OpenArchive::new`.
   - Capped `MAX_ARCHIVE_ENTRIES = 100_000` in `src/archive.rs` (`list_zip_pages_with_limit`, `list_rar_pages`, `read_comic_info`, `rar_worker_loop`).
10. **`AUDIT-014` (HIGH, deferred to Wave 4):** Check `allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT)` in `MipmapGenerator::new` / `select_color_texture_format` (`vendor/gpui-fast-wgpu`).
11. **`AUDIT-028`, `AUDIT-029`, `AUDIT-030` (MEDIUM, deferred):** Use `.get(..total)` in `luma_to_bgra`/`rgb_to_bgra`, `saturating_add(1)` in `Book::progress`/`is_finished`, and bound CBR multi-page probing.

---

## Wave 3 — UI/UX Polish, Focus & Responsive Layout (Completed for `008`, `009`, `010`)

12. **`AUDIT-008` (HIGH) — FIXED:** Added `BookAction::Details` ("View Details") to `menu::book_menu` and wired dispatch in `src/app/actions.rs`.
13. **`AUDIT-009` (HIGH) — FIXED:** Added `Yomu::is_search_focused(window, cx)` (`src/app/state.rs`), stopped `MouseButton::Left` propagation on `main-search-input-box` (`src/ui/toolbar.rs`), and wired `search_focused` into `on_library_key` and root `on_mouse_down`.
14. **`AUDIT-010` (HIGH) — FIXED:** Moved `SettingsModal`, `Properties`, and `Help` initial focus into `dialog-layer` (`modal_focus`), allowed `Tab`/`S-tab`/`C-q` propagation, and forwarded modal shortcuts to `on_overlay_key` (preserving existing `AlertDialog` `Enter`-to-confirm contract tested in `src/tests.rs`).
15. **`AUDIT-023`, `AUDIT-024`, `AUDIT-025` (MEDIUM, deferred):** Align `selected_ids()` with `selection.len()`, bump `layout_version` in `rebuild_spread_plan()`, and strip `"series:"`/`"directory:"` in `enter_group`.
16. **`AUDIT-041`–`AUDIT-053`, `AUDIT-077`–`AUDIT-083` (MEDIUM/LOW, deferred):** Fix `ContinueReading` keyboard nav & Hero label, List-mode focus ring on selected items, `480×360` responsive layouts (`Help`, `Toolbar`, `Reader`, `Sidebar`, `Settings`, `Details`), import progress indicator, duplicate `continuous` setting, `app_shortcuts` accuracy, Wayland CSD drag/close, `Gruvbox Light` muted contrast, and `System` startup appearance.

---

## Wave 4 — Performance, Memory & Persistence Scaling

17. **`AUDIT-014` (HIGH) — FIXED:** Added `color_atlas_supports_render_attachment` + `RENDER_ATTACHMENT`-aware `select_color_texture_format` and `MipmapGenerator::new(..., supports_render_attachment)` gating in `vendor/gpui-fast-wgpu/src/{wgpu_context.rs, wgpu_atlas.rs}`.
18. **`AUDIT-016` (HIGH) — FIXED:** Implemented `Library::remove_batch` (`Vec::retain` + single `rebuild_index()`) and offloaded `remove_book_covers` to `cx.background_executor()` (`src/library.rs`, `src/app/actions.rs`).
19. **`AUDIT-026`, `AUDIT-027` (MEDIUM, deferred):** Serialize `covers_dir` mutations behind a background mutex; add generation token to `step_volume`.
20. **`AUDIT-031`–`AUDIT-035` (MEDIUM, deferred):** Reset TLS `RESIZER` buffers after >4M-pixel resizes, stream `Library::save` with `BufWriter` + compact JSON (`to_writer`), eliminate extra `rgb_to_bgra` buffer, cache flat `items` in `LibraryRowCache`, and remove redundant `harvest_from_library` from `save_library`.

---

## Wave 5 — Architecture, Dead Code & Test Coverage (High items completed for `018`–`022`; `017` deferred)

20. **`AUDIT-020`–`AUDIT-022` (HIGH) — FIXED:** Moved `directory_groups`/`book_belongs_to_group`/`sort_groups` to Tier 1 (`src/library.rs`) and reused `book_matches_book_group` in `step_volume`; relocated `reader_state.rs` from `src/ui/` to `src/app/`; moved `render_reader` to `src/app/views/reader.rs` and `impl Yomu` out of `src/main.rs` into `src/app/state.rs`. (`AUDIT-036`–`AUDIT-040` Medium deferred.)
21. **`AUDIT-054`–`AUDIT-056`, `AUDIT-084` (MEDIUM/LOW, deferred):** Remove dead `RemoveSelected`, 5 unused `vim::Action` variants, `Reader::animate` branches, unused helpers/params, and consolidate `render_settings_view` callbacks into `SettingsAction`.
22. **`AUDIT-018`–`AUDIT-019` (HIGH) — FIXED; `AUDIT-017` (HIGH, deferred):** Added `reload_custom_themes` tests (`src/app/theme_controller.rs`) and `BoundedCoverCache::load` / byte-budget eviction / `trim_for_reader` tests (`src/ui/cover_cache.rs`). `AUDIT-017` (`gpui-fast-wgpu` missing upstream `rounded_clip_fixtures.rs`) remains deferred. (`AUDIT-057`–`AUDIT-059` Medium deferred.)
