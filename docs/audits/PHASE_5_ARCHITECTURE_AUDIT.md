# Phase 5 — Architecture, Maintainability & Complexity Audit

**Date:** 2026-11-27  
**Scope:** Full-codebase architectural, state-ownership, duplication, abstraction, error-handling, and concurrency audit across Tier 1 (`src/*.rs`), Tier 2 (`src/ui/`), and Tier 3 (`src/app/`, `src/main.rs`).

---

## 1. Current Architecture Overview

Yomu is structured into three cleanly enforced architectural tiers under `#![forbid(unsafe_code)]`:
- **Tier 1 — Core Domain (`src/lib.rs` + 12 domain modules):** GUI-independent Rust (`archive`, `imaging`, `layout`, `library`, `menu`, `motion`, `pagecache`, `progress`, `search`, `selection`, `util`, `vim`). Zero `gpui` / `gpui-kit` imports.
- **Tier 2 — Presentation (`src/ui/`):** 12 presentation modules (`components`, `continue_reading`, `cover_cache`, `details`, `library_view`, `overlays`, `reader`, `scroll`, `settings_view`, `sidebar`, `theme`, `toolbar`). Zero direct `crate::app` imports; communicates exclusively via `Props` and callbacks.
- **Tier 3 — Application Orchestration (`src/app/` + `src/main.rs`):** Root `Yomu` entity (`state.rs`) with focused orchestration modules (`actions`, `desktop`, `import`, `keybindings`, `persistence`, `reader_controller`, `theme_controller`, `views/*`) and GPUI lifecycle/event entry (`src/main.rs`).

---

## 2. Module Responsibility Map

| Tier | Module | Prod Lines | Test Lines | Primary Responsibility |
|---|---|---|---|---|
| 1 | `src/library.rs` | 1,696 | 1,358 | `Book`, `Library`, `DataDirs`, atomic JSON persistence, import discovery |
| 1 | `src/archive.rs` | 932 | 1,093 | CBZ/CBR/ZIP/RAR/Folder enumeration, `RarSession` worker, `ARCHIVE_POOL` |
| 1 | `src/layout.rs` | 559 | 431 | Fit modes, zoom/scroll geometry, dual-page `SpreadPlan` |
| 1 | `src/progress.rs` | 405 | 272 | `ProgressStore` v1 sidecar, recovery outcomes, migration |
| 1 | `src/pagecache.rs` | 570 | 254 | Adaptive RAM budget, `DecodeAdmissionController`, eviction planning |
| 1 | `src/motion.rs` | 540 | 221 | `KineticScroll`, `PageTransition`, VSync frame delta helpers |
| 1 | `src/imaging.rs` | 375 | 395 | JPEG/PNG/WebP/GIF decoding, SIMD resizing, BGRA conversion, covers |
| 1 | `src/menu.rs` | 390 | 180 | Context menu action generation & confirmation rules |
| 1 | `src/vim.rs` | 290 | 121 | Vim key token & count parser -> `Action` |
| 1 | `src/selection.rs` | 200 | 113 | Multi-selection state machine |
| 1 | `src/util.rs` | 140 | 42 | Natural sort, FNV-1a, date/size formatting |
| 1 | `src/search.rs` | 70 | 37 | Case-insensitive substring matching |
| 2 | `src/ui/reader.rs` | 1,731 | 252 | Reader presentation (`render_reader`, `reader_header`, `lateral_turners`) **AND** `Reader` / `ContinuousLayoutCache` state |
| 2 | `src/ui/library_view.rs` | 1,012 | 0 | Card/list row rendering, `LibraryRowCache`, `directory_groups` |
| 2 | `src/ui/settings_view.rs` | 982 | 0 | 6-tab Settings modal UI |
| 2 | `src/ui/theme.rs` | 570 | 64 | Built-in & custom `themes.toml` loading, `UiColors` |
| 2 | `src/ui/details.rs` | 380 | 0 | Manga Details view |
| 2 | `src/ui/continue_reading.rs` | 413 | 0 | Continue Reading dashboard |
| 2 | `src/ui/toolbar.rs` | 381 | 0 | 52px top toolbar & selection bar |
| 2 | `src/ui/components.rs` | 263 | 77 | Sizing tokens, `toolbar_icon_button`, `compute_responsive_grid` |
| 2 | `src/ui/scroll.rs` | 260 | 46 | `PlatformScrollController` |
| 2 | `src/ui/sidebar.rs` | 253 | 0 | 240px navigation sidebar |
| 2 | `src/ui/overlays.rs` | 215 | 21 | Dialog payloads (`ConfirmDialog`, `SeriesDialog`, `Overlay`) & `help_overlay` |
| 2 | `src/ui/cover_cache.rs` | 100 | 49 | 256-entry `BoundedCoverCache` |
| 3 | `src/app/reader_controller.rs` | 1,585 | 325 | `Reader` lifecycle, async decode/prefetch, navigation, zoom/fit, gestures |
| 3 | `src/app/state.rs` | 816 | 0 | `Yomu` struct, initialization, navigation history, sorted cache, search |
| 3 | `src/app/actions.rs` | 750 | 0 | Context menus, confirmations, series dialog, removal |
| 3 | `src/app/views/library.rs` | 748 | 0 | Library view adapter & `v_virtual_list` wiring |
| 3 | `src/app/keybindings.rs` | 480 | 153 | Global/overlay/reader/library key dispatch |
| 3 | `src/app/persistence.rs` | 377 | 1,007 | Async save queues, debouncing, 4-tier graceful shutdown |
| 3 | `src/app/views/settings.rs` | 235 | 126 | Settings modal adapter & async cache size |
| 3 | `src/app/views/shell.rs` | 352 | 0 | Two-pane shell, status bar, stillness timer |
| 3 | `src/app/views/continue_reading.rs` | 326 | 0 | Continue Reading cache & adapter |
| 3 | `src/app/import.rs` | 346 | 0 | File/folder import pipeline & data reset |
| 3 | `src/app/desktop.rs` | 180 | 49 | XDG `.desktop` & icon installation |
| 3 | `src/app/theme_controller.rs` | 226 | 0 | Theme/border/rounding orchestration |
| 3 | `src/main.rs` | 1,048 | 0 | Entry point, window setup, `Render`, `Overlay` dialog wrappers (Wait: `main.rs` has 1,048 prod lines) |

---

## 3. Oversized or Overly Complex Modules

1. **`src/ui/reader.rs` (1,731 prod lines) — [High]:**
   - **Problem:** Mixes two distinct responsibilities: (a) stateless GPUI presentation (`render_reader`, `reader_header`, `lateral_turners`, `page_layer`, `reader_error`), and (b) `Reader` mutable runtime state (`Reader`, `ContinuousLayoutCache`, `CachedPageCounter`, `Page`, `Outgoing`, `Drag`, `WheelParams`).
   - **Solution:** Extract `Reader`, `ContinuousLayoutCache`, `CachedPageCounter`, and reader state types into `src/ui/reader_state.rs`, re-exporting them from `src/ui/reader.rs` (or importing directly) so presentation and state machine are cleanly separated without changing any runtime behavior.
2. **`src/app/reader_controller.rs` (1,585 prod lines) — [Low / Defer]:**
   - **Assessment:** All methods are cohesive `impl Yomu` reader-controller methods sharing `self.reader`, `self.decode_admission`, and `self.garbage`. Splitting into multiple `impl Yomu` files would scatter tightly coupled state without reducing complexity. **Intentionally retained as one file.**
3. **`src/library.rs` (1,696 prod lines) & `src/archive.rs` (932 prod lines) — [Low / Defer]:**
   - **Assessment:** ~45–54% of their line counts are `#[cfg(test)]` unit tests. Production logic is cohesive and well-structured. **Intentionally retained intact.**

---

## 4. State Ownership Problems

- **Overall Assessment:** State ownership is strong after Phases 1–4. `Yomu` owns `Library`, `ProgressStore`, `Selection`, `Reader`, `Overlay`, and `garbage`. `MainView` and `Overlay` have clear single owners.
- **Minor Finding (`src/ui/library_view.rs:195`, `src/main.rs:573`) — [Medium]:**
  - `Yomu::enter_group` (`src/main.rs:573`) is marked `#[allow(dead_code)]` while `enter_group_named` is the actual production path. Verify if `enter_group` has any callers (including tests) and remove if dead.
  - `LibraryGroup::name` (`src/ui/library_view.rs:195`) is marked `#[allow(dead_code)]`; verify if any code/tests read it.

---

## 5. Duplicated Logic

1. **Stale Temporary File Cleanup (`src/library.rs:954-966` & `src/progress.rs:282-294`) — [Medium]:**
   - **Problem:** Both `Library::load_metadata` and `ProgressStore::load_with_outcome` repeat the exact same `fs::read_dir(parent)` loop removing `<prefix>.tmp.*` and `<legacy>.tmp` files.
   - **Solution:** Extract `pub(crate) fn cleanup_stale_tmp_files(target_file: &Path, tmp_prefix: &str, legacy_tmp_name: &str)` in `src/library.rs` (alongside `write_bytes_atomically`) and call it from both `Library::load_metadata` and `ProgressStore::load_with_outcome`.
2. **Display Page Number & Progress Calculation (`src/ui/library_view.rs`, `src/app/views/continue_reading.rs`, `src/ui/details.rs`) — [High]:**
   - **Problem:** `let total = book.page_count; let current = if book.opened { (book.current_page + 1).min(total) } else { 0 };` is repeated across 5 call sites, with `continue_reading.rs` omitting `.min(total)` (risking `Page N+1 of N` if `current_page` ever equals `page_count` on edge cases).
   - **Solution:** Add `Book::display_page_number(&self) -> usize` in `src/library.rs` returning `if self.opened { self.current_page.saturating_add(1).min(self.page_count) } else { 0 }`, and reuse it across all views.

---

## 6. Unnecessary Abstractions

- **Assessment:** After Phase 2 and Phase 4 cleanups, Yomu has minimal speculative abstractions (no single-impl traits or over-generic wrappers).
- **Finding (`src/ui/library_view.rs:237`) — [Low]:**
  - `manual_series.unwrap().to_string()` inside `GroupKey::Series(series)` unwraps an `Option` that was already matched; `series` is already available in the match arm (`GroupKey::Series(series) => (format!("series:{series}"), series.into_owned())`).

---

## 7. Error-Handling Issues

1. **Avoidable `.unwrap()` in Cache Access (`src/app/state.rs:564`, `src/app/views/continue_reading.rs:171`) — [High]:**
   - **Problem:** Both `Yomu::sorted_books` (`src/app/state.rs:564`) and `render_continue_reading_view` (`src/app/views/continue_reading.rs:171`) mutate an `Option<Cache>` in an `if needs_recompute { *cache = Some(...); }` block and then call `cache.as_ref().unwrap()`.
   - **Solution:** Return `&Cache` directly from an `if let Some(cached) = cache.as_ref().filter(|_| !needs_recompute)` or `cache.insert(...)` pattern — zero `.unwrap()`, zero panics, identical performance.
2. **Avoidable `.unwrap()` in `src/ui/library_view.rs:237` — [Medium]:**
   - Eliminated by using `series.into_owned()` directly in the `GroupKey::Series(series)` match arm.
3. **Compile-time constant `.unwrap()` in `src/ui/toolbar.rs:140` — [Low]:**
   - `Keystroke::parse(...)` on `"cmd-k"` / `"ctrl-k"` is infallible; replace `.unwrap()` with `.expect("valid search shortcut keystroke")` or `.ok()` with `.when_some(...)` so production code has zero bare `.unwrap()`.

---

## 8. Async / Concurrency Concerns

- **Assessment:** Verified `app/persistence.rs` (lock-free `AtomicU64` sequence + background `write_lock: Arc<Mutex<()>>`), `app/reader_controller.rs` (`Arc<AtomicBool>` cancellation tokens with `Arc::ptr_eq`, `DecodeAdmissionController` CAS budget), and `archive.rs` (`RarSession` thread + channel RAII drop, `ARCHIVE_POOL` metadata validation). No deadlocks, no UI-thread blocking I/O, and 4-tier shutdown isolation is intact.

---

## 9. Potential Dependency-Boundary Violations

- **Verified Clean:**
  - `src/ui/` has **0** imports of `crate::app`.
  - Tier 1 (`src/*.rs`) has **0** `gpui` / `gpui-kit` imports.

---

## 10. Prioritized Implementation Plan

| Priority | Item | Risk | Stage |
|---|---|---|---|
| **High** | Eliminate `.unwrap()` in `Yomu::sorted_books` (`src/app/state.rs`) and `render_continue_reading_view` (`src/app/views/continue_reading.rs`) | Low | Stage B |
| **High** | Unify `Book::display_page_number(&self)` in `src/library.rs` across `library_view.rs`, `continue_reading.rs`, and `details.rs` | Low | Stage B |
| **High** | Decompose `src/ui/reader.rs` by extracting `Reader` + `ContinuousLayoutCache` + `CachedPageCounter` state into `src/ui/reader_state.rs` | Low | Stage C |
| **Medium** | Consolidate `cleanup_stale_tmp_files` between `src/library.rs` and `src/progress.rs` | Low | Stage D |
| **Medium** | Eliminate `manual_series.unwrap()` in `src/ui/library_view.rs` and bare `.unwrap()` in `src/ui/toolbar.rs`; check/remove dead `enter_group` if unused | Low | Stage D |
| **Low** | Update `docs/architecture.md` and `docs/agent-handoff.md` | Low | Stage D |
