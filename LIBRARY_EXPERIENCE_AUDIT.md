# Yomu — Library Experience Audit (Phase G)

**Date:** 2026-12-01  
**Audited Files:** [`src/ui/sidebar.rs`](file:///home/sabisho/Projects/yomu/src/ui/sidebar.rs), [`src/ui/toolbar.rs`](file:///home/sabisho/Projects/yomu/src/ui/toolbar.rs), [`src/ui/library_view.rs`](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs), [`src/ui/continue_reading.rs`](file:///home/sabisho/Projects/yomu/src/ui/continue_reading.rs), [`src/ui/details.rs`](file:///home/sabisho/Projects/yomu/src/ui/details.rs), [`src/app/views/shell.rs`](file:///home/sabisho/Projects/yomu/src/app/views/shell.rs), [`src/app/views/library.rs`](file:///home/sabisho/Projects/yomu/src/app/views/library.rs), [`src/app/keybindings.rs`](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs)

---

## 1. Sidebar Navigation & Series/Folder Collections

- **Current Implementation (`src/ui/sidebar.rs`, `src/app/views/shell.rs`):**
  - Persistent 240px left sidebar (`SidebarCollapsible::Offcanvas`, auto-collapses on narrow windows with `narrow-close` button).
  - Primary sections: **Continue Reading** and **All Manga** with `stat_badge` counts.
  - **COLLECTIONS** section is **already implemented** using `v_virtual_list("sidebar-collections-list")`, `ensure_sidebar_collections_cache()`, `CollectionSort` dropdown (`collections-sort-btn`), independent `collections_scroll` + `PlatformScrollController`, active highlight synced to `open_group`, and right-click `build_group_context_menu`.
- **Assessment:** **Already acceptable.** Users can jump directly to any series or folder from the sidebar without scrolling or searching the main grid, even in 10,000-book libraries.

---

## 2. Main Library, Toolbar, Search, Grouping & Selection

- **Search (`src/ui/toolbar.rs`, `src/app/keybindings.rs`):** Centered `Input` (`main-search-input`) with `Ctrl+K` / `Ctrl+F` / `/` activation, clear button, and `Esc` two-step clear/close. **Already acceptable.**
- **Sorting, Grouping & Covers (`src/app/views/library.rs`, `src/ui/library_view.rs`):** Supports Grid/List toggle, Series/Folder grouping toggle, 5 sort modes (`Default`, `Title`, `Date Added`, `Last Read`, `Progress`), responsive `v_virtual_list` row caching, and translucent cover-art badges. **Already acceptable.**
- **Selection & Bulk Actions:** Multi-select via `Ctrl+Click`, `Shift+Click`, checkboxes, `Ctrl+A`, and in-place selection toolbar (`Select All`, `Unselect All`, `Remove`, `Cancel`). **Already acceptable.**
- **Import & Empty States:** Dedicated `Import Files` and `Import Folder` buttons in sidebar footer and empty library states (`Empty`), non-blocking XDG portal file dialogs, and toast progress/summary (`ImportReport::summary`). **Already acceptable.**

---

## 3. Confirmed Library UX Issues & Gaps

### Issue L1 [High-Impact Usability]: Broken `Enter` Key & Missing Keyboard Grid/List Navigation
- **Current Behavior:** `src/ui/overlays.rs:166` documents `("Continue / Open Manga", "Enter or Left Click")`, but `on_library_key` (`src/app/keybindings.rs:126-175`) ignores `Enter`, ignores arrow/`hjkl` grid navigation, and maps `"x"` to `order.first()` only.
- **Problem:** Keyboard-first users cannot browse cards/rows or open a book with `Enter` in `All Manga` or `Continue Reading`.
- **Recommendation:** Track a focused book/group index in `All Manga` (syncing with `v_virtual_list` scroll) with arrow/`hjkl` movement, `Enter` to open, and `x` to toggle selection on the focused item.

### Issue L2 [Functional Gap]: Placeholder Metadata & Synopsis in Details Inspector
- **Current Behavior:** `src/ui/details.rs:71-81` renders synthesized text (`"Part of the {series} series. {page_count} pages."`) and generic tags (`["Manga", "Archive"]`).
- **Problem:** Users inspecting a manga volume see synthetic filler instead of author, artist, volume/chapter, or synopsis metadata when embedded in `ComicInfo.xml`.
- **Recommendation:** Parse optional `ComicInfo.xml` from CBZ/CBR/folder roots on import (storing optional metadata on `Book`) and fall back gracefully to clean page/format facts without synthetic filler.
