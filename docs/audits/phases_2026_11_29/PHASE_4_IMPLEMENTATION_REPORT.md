# Phase 4 — Performance Audit & Targeted Optimization Implementation Report

**Date:** 2026-11-29  
**Scope:** Library lookup scaling, settings deserialization, group/view hot paths, search & pagecache eviction, UI render-loop allocations, and archive path normalization.  
**Baseline (post-Phase 3):** 481 active tests passing (207 lib + 274 bin; 18 ignored).

---

## 1. Audited Components & Identified Bottlenecks

1. **`Library` ID lookups & bulk import scaling (`src/library.rs`)**
   - **Original Bottleneck:** `Library::get`, `Library::get_mut`, `Library::update_progress`, and `Library::add` performed `O(N)` linear scans over `self.books`, making bulk imports of `N` books `O(N^2)` and frequent progress/dimension lookups `O(N)`. `get_mut` also bumped `mutation_seq` even when returning `None`.
   - **Optimization:** Added `#[serde(skip)] index_by_id: HashMap<String, usize>` maintained incrementally across `add`, `remove`, `clear_all_data`, and rebuilt on `load_metadata_with_outcome` (`rebuild_index`). `get`, `get_mut`, `update_progress`, and `add` duplicate checks are now `O(1)`.

2. **Settings deserialization & import syscalls (`src/library.rs`)**
   - **Original Bottleneck:** `Settings::from_value` cloned `serde_json::Value` 9 times (`serde_json::from_value(v.clone())`). `title_for` issued an extra `path.is_dir()` `stat()` syscall even though `build_book` already knew `kind: SourceKind`.
   - **Optimization:** Replaced `serde_json::from_value::<T>(v.clone())` with `T::deserialize(v)` (zero `Value` cloning) and passed `kind: SourceKind` to `title_for(path, kind)`.

3. **Group matching, context menus & stale-group fallback (`src/ui/library_view.rs`, `src/app/actions.rs`, `src/app/views/library.rs`)**
   - **Original Bottleneck:** `book_belongs_to_group` allocated `parent.display().to_string()` for every book checked; `build_group_context_menu` called `directory_groups(self.library.books())` (allocating a `HashMap` of all groups) just to collect IDs for one group; `render_all_manga_view` called `self.get_sorted_books()` a second time when `open_group` no longer existed.
   - **Optimization:** `book_belongs_to_group` now compares `parent == Path::new(group_path)` (zero allocations); `build_group_context_menu` filters `self.library.books()` directly for `group_key`; `render_all_manga_view` reuses `sorted_books` on stale-group fallback.

4. **Book cloning in `actions.rs`, `PreparedQuery` char folding & `PageCache` eviction (`src/app/actions.rs`, `src/search.rs`, `src/pagecache.rs`)**
   - **Original Bottleneck:** `run_book_action` and `open_properties_dialog` cloned the entire `Book` struct (including `page_dimensions` `BTreeMap` and `marks`) just to pass `&Book` to `menu::confirmation` / `menu::properties`. `PreparedQuery::contains_ignore_case` rebuilt `[char; 64]`/`Vec<char>` on every non-ASCII book haystack. `plan_eviction_with_keep` sorted `current` only to skip it and called `keep.contains` inside `sort_by_key` on an already-filtered `Vec`.
   - **Optimization:** Borrow `&Book` directly in `run_book_action` and `open_properties_dialog`; lazily cache `OnceCell<Vec<char>>` on `PreparedQuery::Ascii` so non-ASCII haystacks reuse folded query chars; filter `entry.index != current` before sorting in `plan_eviction_with_keep` and drop the redundant `keep.contains` sort key.

5. **UI render-loop & archive hot-path allocations (`src/ui/toolbar.rs`, `src/archive.rs`)**
   - **Original Bottleneck:** `toolbar.rs` allocated the `Sort: ...` `format!` string twice per frame (`.tooltip` + `.accessibility_label`). `archive.rs` duplicated the `Cow<str>` backslash-to-slash path normalization in `rar_worker_loop` and `probe_pages_dimensions`.
   - **Optimization:** Format `sort_label: SharedString` once per frame in `toolbar.rs`; extracted `normalize_entry_path(&Path) -> Cow<'_, str>` in `archive.rs`.

---

## 2. Benchmark Measurements (`perf_stage4_virtual_grid_instantiation_and_scroll_audit`)

| Model Size | Baseline Initial Partition | Post-Phase 4 Initial Partition | Baseline Cached Scroll | Post-Phase 4 Cached Scroll |
|---|---|---|---|---|
| 100 Books | 0.151 ms | 0.159 ms | 0.0126 ms | 0.0119 ms |
| 1000 Books | 1.376 ms | 1.099 ms | 0.0132 ms | 0.0124 ms |
| 5000 Books | 4.856 ms | 5.135 ms | 0.0123 ms | 0.0119 ms |
| 10000 Books | 11.093 ms | 10.525 ms | 0.0120 ms | 0.0120 ms |

*(Note: Debug-profile timings on a live workstation vary slightly run-to-run; virtual grid scroll remains ~12 µs/frame with ~35 cards instantiated regardless of library size up to 10,000 books.)*

---

## 3. Files Modified & Regression Tests Added

- **Files Modified:** `src/library.rs`, `src/ui/library_view.rs`, `src/app/views/library.rs`, `src/app/actions.rs`, `src/pagecache.rs`, `src/search.rs`, `src/ui/toolbar.rs`, `src/archive.rs`.
- **Test Added:** `library::tests::library_id_index_stays_consistent_across_mutations_and_reload` (verifies `O(1)` `index_by_id` across `add`, duplicate rejection, `remove`, shifted `get`/`get_mut`/`update_progress`, `save` + `load_metadata`, and `clear_all_data`).

---

## 4. Validation Results (`devenv shell`)

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **482 active tests passed**, 0 failed (lib: 208 passed, 2 ignored; bin: 274 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly (`48.07s`) |
| `devenv shell cargo test --bin yomu perf_stage4_virtual_grid_instantiation_and_scroll_audit -- --ignored --nocapture` | `0` | Passed (`0.24s`) |

---

## 5. Remaining Bottlenecks & Known Limitations

- **Per-frame `format!` / `Vec` allocations in `settings_view.rs`, `details.rs`, `continue_reading.rs`, `sidebar.rs`, and `reader.rs`:** Secondary UI views (Settings tabs, Details metadata, Continue Reading queue) still construct display strings per frame; left untouched to keep Phase 4 focused and avoid broad view-prop API churn.
- **RAR `probe_page_dimensions`:** Still decompresses the full entry in memory when probing a single RAR page header (constrained by `unrar` streaming API).
- **Live Wayland Validation:** **Not performed** in this headless CLI environment (**UNVERIFIED**).
