# Yomu — Final Audit Remediation, Stage 2: Library Navigation and Consistency

**Date:** 2026-12-01  
**References:** [FINAL_INTEGRATED_AUDIT_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_INTEGRATED_AUDIT_REPORT.md), [FINAL_AUDIT_REMEDIATION_STAGE1_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_AUDIT_REMEDIATION_STAGE1_REPORT.md)  
**Scope:** Stale `LibraryRowCache` navigation reads, `Downloads` view inspection, focus/nav-history reconciliation on book removal, and documentation reconciliation.

---

## 1. Stale `LibraryRowCache` Reads (`src/ui/library_view.rs`, `src/app/views/library.rs`)

### Root Cause
`LibraryRowCache` was updated only inside `render_all_manga_view`, while `library_nav_items()` read `self.library_row_cache.borrow()` directly. Keyboard navigation invoked immediately after entering/exiting a group, changing search/sort/grouping, or mutating the library (before the next render pass) could read stale rows.

### Implementation Details
- Added `LibraryRowCache::is_logically_valid(...)` in [src/ui/library_view.rs](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs) and reused it inside `LibraryRowCache::is_valid(...)`.
- Extracted `build_library_items(...)` and added `ensure_library_nav_rows(&self)` in [src/app/views/library.rs](file:///home/sabisho/Projects/yomu/src/app/views/library.rs):
  - When `is_logically_valid` holds, `ensure_library_nav_rows` returns immediately with zero rebuild.
  - When state has changed since the last render, it refreshes logical `rows` in-place while clearing pixel geometry (`card_w = 0.0`) so `render_all_manga_view` still recomputes `item_sizes` on the next paint.
- Called `ensure_library_nav_rows()` at the start of `library_nav_items()` and removed the inconsistent `current_view_order_shared()` fallback.

---

## 2. `Downloads` View Inspection

### Factual Finding
Inspecting `MainView` and `SidebarSection` in [src/ui/sidebar.rs](file:///home/sabisho/Projects/yomu/src/ui/sidebar.rs) and all view adapters under `src/app/views/` confirms that **no `Downloads` view or `MainView::Downloads` variant exists** in the current codebase (`MainView` has only `ContinueReading`, `AllManga`, and `Details(String)`). No synthetic `Downloads` view or shortcuts were invented or added.

---

## 3. Stale Focus & Navigation History After Removal (`src/app/actions.rs`)

### Root Cause
`remove_books_domain` removed books from `Library`, `ProgressStore`, `Selection`, and `open_group`, but left `focused_library_item` and `nav_history` untouched.

### Implementation Details
- Updated `remove_books_domain` in [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs):
  - Captures the pre-removal focus index via `library_nav_items()`.
  - Calls `reconcile_focus_after_removal(old_focus_pos)`: preserves `focused_library_item` if still present in post-removal items, relocates it to the adjacent visible item (`old_ix.min(post_items.len() - 1)`) if the focused item/group disappeared, or clears it to `None` when no items remain.
  - Calls `prune_nav_history()`: removes `NavDestination::Details(id)` for deleted books and `NavDestination::Group { key, .. }` for groups with zero remaining books, deduplicates adjacent entries, and clamps `nav_history_idx`.

---

## 4. Documentation Reconciliation (`AGENTS.md`, `docs/agent-handoff.md`)

- Updated [AGENTS.md](file:///home/sabisho/Projects/yomu/AGENTS.md):
  - Test baseline: `391` -> `524` active tests (`226` lib + `298` bin + `20` ignored = `544` total).
  - Global allocator version: `tikv-jemallocator = "0.6.1"` -> `"0.7.0"` (matching [Cargo.toml](file:///home/sabisho/Projects/yomu/Cargo.toml)).
  - Platform target description: `Wayland-native by default with optional x11 Cargo feature` (matching `Cargo.toml`).
  - Documented `devenv shell cargo test -p gpui-fast-wgpu` in Section 5, noting its upstream `rounded_clip_fixtures.rs` dependency.
- Updated [docs/agent-handoff.md](file:///home/sabisho/Projects/yomu/docs/agent-handoff.md):
  - Updated active test baseline (`524` active tests) and Stage 2 milestone summary, plus `cargo test -p gpui-fast-wgpu` note in Section 5.
  - Historical Phase 10/16 summaries mentioning the earlier `256`-entry cover cache were left untouched as historical records.

---

## 5. Tests Added ([src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs))

- `tests::test_stage2_library_row_cache_immediate_nav_after_mutations`: verifies `move_library_focus` and `toggle_focused_library_selection` immediately after `enter_group_named`, `exit_group`, `search_query` update, and `remove_book` without an intervening render.
- `tests::test_stage2_removal_relocates_or_clears_focus_and_prunes_nav_history`: verifies preserving valid focus on unrelated removal, relocating focus on focused-book removal, clearing focus when empty, and pruning `Details(removed_id)` from `nav_history`.

---

## 6. Validation Results (`devenv shell`)

- `cargo fmt --all -- --check`: **exit 0**
- `cargo check --all-targets --all-features`: **exit 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
- `cargo test --all-targets`: **524 passed, 0 failed** (`226 passed; 0 failed; 2 ignored` lib + `298 passed; 0 failed; 18 ignored` bin; `20` ignored benchmarks; `544` total)
- `cargo build --release`: **exit 0**
- `cargo test -p gpui-fast-wgpu`: **exit 101 (pre-existing upstream packaging limitation)** — fails to compile `vendor/gpui-fast-wgpu/src/fast/layers/tests.rs:124` (`mod rounded_clip_tests;`) because `../../../../gpui/src/fast/rounded_clip_fixtures.rs` is not present outside the upstream monorepo. Not a Stage 2 regression.

---

## 7. Remaining Limitations

- `vendor/gpui-fast-wgpu` unit tests cannot compile in isolation without the upstream `gpui` monorepo fixture file (`rounded_clip_fixtures.rs`).
- Live Wayland interactive keyboard/pointer injection, compositor screenshots, driver VRAM counters, fractional HiDPI scaling, and Windows/macOS runtimes remain **UNVERIFIED** in this environment.
