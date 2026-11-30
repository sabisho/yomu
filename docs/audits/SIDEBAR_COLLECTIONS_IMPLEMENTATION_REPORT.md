# Scrollable Manga Collections in the Main Sidebar — Implementation Report

**Date:** 2026-11-30  
**Status:** Complete  

---

## 1. Architecture Findings

- **Grouping & Navigation Reuse:** Yomu already derives logical series and directory collections via `directory_groups(books.iter())` (`src/ui/library_view.rs`) and navigates groups via `Yomu::enter_group_named` / `Yomu::open_group` / `NavDestination::Group` (`src/app/state.rs`, `src/main.rs`).
- **GPUI Kit 0.11.0 `Sidebar` Behavior:** `Sidebar` (`vendor/gpui-component/src/sidebar/mod.rs:462-496`) wraps its `content` groups in a single `list(...)`, which would scroll `LIBRARY` primary navigation together with a tall collection group. Placing a bounded-height `v_virtual_list` + `Scrollbar::vertical` + `ScrollBounce` inside a `SidebarGroup` (`AppSidebarGroup::Collections`) keeps `LIBRARY` and `Settings` anchored while giving the Collections list $O(1)$ virtualized, independent scrolling.
- **Flat-View Collection Opening:** Previously, `open_group` filtering in `render_all_manga_view`, `current_view_order_shared`, and `prune_open_group` was gated on `group_series == true`. Removing that gate for `open_group.is_some()` allows clicking any sidebar collection to open it even when the main library grid is in flat Volumes mode.

---

## 2. Design & Implementation Decisions

1. **No Duplicate Collection Model:** Collections are derived directly from `directory_groups` and cached in `Yomu.sidebar_collections_cache` keyed by `(mutation_seq, progress_seq, books_len, collection_sort)`.
2. **Sorting & Persistence:** Added `CollectionSort` (`NameAsc`, `NameDesc`, `RecentlyAdded`, `RecentlyRead`, `BookCount`) with deterministic tie-breaking (`natural_cmp(&a.name, &b.name)` then `a.key.cmp(&b.key)`), persisted in `Settings.collection_sort` (`#[serde(default)]` + `Settings::from_value`).
3. **Native Components & Context Menus:**
   - `SidebarGroup::new("COLLECTIONS").suffix(...)` hosts the compact `collections-sort-btn` `Button::dropdown_menu_with_anchor` with `PopupMenuItem`s.
   - Each virtualized row renders a native `SidebarMenuItem` (`IconName::Folder`, `.active(open_group == Some(key))`, `stat_badge_label` count suffix, `.on_click(...)`, and `.context_menu(...)` reusing `build_group_context_menu` for Open, Set Series, Mark All Read/Unread, and Remove from Library without touching disk files).
4. **Collapsed Sidebar Behavior:** When collapsed, the `COLLECTIONS` group is hidden so the collapsed icon rail, `Import`, and `Settings` footer remain unobstructed.

---

## 3. Files Modified

- `src/library.rs` — Added `CollectionSort` enum and `Settings.collection_sort` (with `Default` and lenient `Settings::from_value` deserialization).
- `src/ui/library_view.rs` — Added `SidebarCollectionEntry`, `build_sidebar_collections(...)`, and unit test `test_build_sidebar_collections_sorting_and_tie_breaking`.
- `src/app/state.rs` — Added `SidebarCollectionsCache`, `collections_scroll: VirtualListScrollHandle`, `set_collection_sort`, and `ensure_sidebar_collections_cache`.
- `src/ui/sidebar.rs` — Added `AppSidebarGroup`, `CollectionsBody`, `COLLECTIONS` `SidebarGroup` with sort dropdown suffix (`collections-sort-btn`), bounded scroll area (`sidebar-collections-scroll`), and empty state.
- `src/app/views/shell.rs` — Built virtualized `v_virtual_list` (`sidebar-collections-list`) of native `SidebarMenuItem`s with `ScrollBounce` and `Scrollbar::vertical`.
- `src/app/views/library.rs` & `src/main.rs` — Enabled `open_group` filtering/pruning regardless of `group_series`; exposed `enter_group_named` as `pub(crate)`.
- `src/tests.rs` — Added `test_sidebar_collections_navigation_sorting_and_persistence` and `test_sidebar_collections_large_list_and_independent_scroll`.

---

## 4. Validation Results

All commands executed inside `devenv shell`:
- `cargo fmt --all -- --check`: exit code 0
- `cargo check --all-targets`: exit code 0
- `cargo clippy --all-targets --all-features -- -D warnings`: exit code 0
- `cargo test --all-targets`: exit code 0
  - `src/lib.rs`: 221 passed, 0 failed, 2 ignored
  - `src/main.rs`: 283 passed, 0 failed, 16 ignored (includes 3 new tests: `test_build_sidebar_collections_sorting_and_tie_breaking`, `test_sidebar_collections_navigation_sorting_and_persistence`, `test_sidebar_collections_large_list_and_independent_scroll`)
  - Total active tests: **504 passed, 0 failed**
- Live Wayland visual appearance: **UNVERIFIED** (validated via headless `TestAppContext` suite; manual visual QA recommended on Wayland for scrollbar thumb spacing and long collection name truncation).

---

## 5. Known Limitations

- `collections_max_h` estimates available sidebar height as `(viewport_height - 340.0).max(96.0)` because GPUI Kit's `Sidebar` wraps its `content` groups in a non-flex `list(...)` container rather than a `flex_1()` column.
