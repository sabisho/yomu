# Phase 5 Implementation Report — Architecture, Maintainability & Complexity Reduction

**Date:** 2026-11-27  
**Scope:** Architecture audit, module decomposition (`src/ui/reader_state.rs`), state-ownership & panic-free cache improvements, deduplication of persistence and page-number logic, and documentation alignment.

---

## 1. Audit Findings

Completed the read-only audit in [`docs/audits/PHASE_5_ARCHITECTURE_AUDIT.md`](PHASE_5_ARCHITECTURE_AUDIT.md). Verified that Yomu's three-tier boundaries are intact (zero `crate::app` imports in `src/ui/`, zero `gpui` imports in Tier 1 `src/*.rs`), and identified specific high- and medium-priority maintainability improvements without rewriting working subsystems.

---

## 2. Issues Actually Addressed

1. **Avoidable `.unwrap()` in Cache Access (`src/app/state.rs`, `src/app/views/continue_reading.rs`):** Replaced `cache.as_ref().unwrap()` in `Yomu::sorted_books` and `render_continue_reading_view` with `cache.insert(...)` / `let Some(cached) = cache_ref.as_ref() else { ... }`.
2. **Duplicated Page-Number Clamping (`src/library.rs`, `src/ui/library_view.rs`, `src/app/views/continue_reading.rs`, `src/ui/details.rs`):** Consolidated 5 repeated `current_page + 1` calculations into `Book::display_page_number(&self) -> usize` (`if self.opened { self.current_page.saturating_add(1).min(self.page_count) } else { 0 }`).
3. **Oversized `src/ui/reader.rs` Decomposition (`src/ui/reader_state.rs`, `src/ui/reader.rs`, `src/ui/mod.rs`):** Extracted `Reader`, `ContinuousLayoutCache`, `CachedPageCounter`, and their unit tests into `src/ui/reader_state.rs`, leaving `src/ui/reader.rs` focused on stateless presentation (`render_reader`, `reader_header`, `lateral_turners`, `page_layer`, `reader_error`, `reader_page_error`).
4. **Duplicated Stale Temp-File Cleanup (`src/library.rs`, `src/progress.rs`):** Extracted `cleanup_stale_tmp_files` in `src/library.rs` and shared it with `ProgressStore::load_with_outcome`.
5. **Remaining Panic/Allowance Cleanups (`src/ui/library_view.rs`, `src/ui/toolbar.rs`, `src/main.rs`):**
   - Replaced `manual_series.unwrap().to_string()` with `manual_series.map(str::to_string).unwrap_or_else(...)` (preserving original-case series names).
   - Replaced bare `.unwrap()` on `Keystroke::parse` in `src/ui/toolbar.rs` with `.expect("valid search shortcut keystroke")`.
   - Removed stale `#[allow(dead_code)]` on `Yomu::enter_group` in `src/main.rs`.

---

## 3. Architectural Changes

- **Presentation vs. Reader State Split:** `src/ui/reader.rs` now owns only reader presentation and `ReaderProps`, while `src/ui/reader_state.rs` owns `Reader` runtime state, `ContinuousLayoutCache`, and `CachedPageCounter` (`pub use super::reader_state::Reader;` preserved in `src/ui/reader.rs` for caller compatibility).
- **Three-Tier Boundary Preserved:** Tier 1 (`src/*.rs`), Tier 2 (`src/ui/`), and Tier 3 (`src/app/`, `src/main.rs`) boundaries remain strictly enforced.

---

## 4. Module Decomposition

- **Created [`src/ui/reader_state.rs`](../../src/ui/reader_state.rs)** (~1,110 lines including 250 lines of unit tests) from the state half of `src/ui/reader.rs`.
- **Intentionally Not Split:** `src/app/reader_controller.rs`, `src/library.rs`, and `src/archive.rs` were kept intact to avoid scattering tightly coupled `impl Yomu` / domain methods across tiny files.

---

## 5. State Ownership Improvements

- `Yomu::sorted_books` (`src/app/state.rs`) and `render_continue_reading_view` (`src/app/views/continue_reading.rs`) now borrow their `RefCell<Option<...>>` caches without panic-prone `.unwrap()` assumptions.

---

## 6. Duplicated Logic Removed

- `Book::display_page_number(&self)` (`src/library.rs`) replaces 5 duplicated page-number formatting/clamping snippets across `library_view.rs`, `continue_reading.rs`, and `details.rs`.
- `cleanup_stale_tmp_files` (`src/library.rs`) replaces duplicated `fs::read_dir` temp-cleanup loops in `library.rs` and `progress.rs`.

---

## 7. Error-Handling Improvements

- Eliminated 3 avoidable `.unwrap()` calls in production paths (`src/app/state.rs`, `src/app/views/continue_reading.rs`, `src/ui/library_view.rs`) and documented the compile-time constant keystroke invariant in `src/ui/toolbar.rs` with `.expect(...)`.

---

## 8. Async / Concurrency Changes

- None required; existing `app/persistence.rs`, `app/reader_controller.rs`, `pagecache::DecodeAdmissionController`, and `archive::RarSession` concurrency invariants were audited and preserved untouched.

---

## 9. Files Changed

- [`docs/audits/PHASE_5_ARCHITECTURE_AUDIT.md`](PHASE_5_ARCHITECTURE_AUDIT.md) — Stage A read-only architecture audit.
- [`src/ui/reader_state.rs`](../../src/ui/reader_state.rs) — Extracted `Reader`, `ContinuousLayoutCache`, `CachedPageCounter`, and unit tests.
- [`src/ui/reader.rs`](../../src/ui/reader.rs) — Focused on reader presentation; re-exports `Reader`.
- [`src/ui/mod.rs`](../../src/ui/mod.rs) — Registered `pub mod reader_state;`.
- [`src/library.rs`](../../src/library.rs) — Added `Book::display_page_number`, `cleanup_stale_tmp_files`, and unit test `display_page_number_is_zero_when_unopened_and_clamped_when_opened`.
- [`src/progress.rs`](../../src/progress.rs) — Reused `crate::library::cleanup_stale_tmp_files`.
- [`src/app/state.rs`](../../src/app/state.rs) — Removed `.unwrap()` in `sorted_books`.
- [`src/app/views/continue_reading.rs`](../../src/app/views/continue_reading.rs) — Removed `.unwrap()` and used `Book::display_page_number`.
- [`src/ui/library_view.rs`](../../src/ui/library_view.rs) — Used `Book::display_page_number` and removed `manual_series.unwrap()`.
- [`src/ui/details.rs`](../../src/ui/details.rs) — Used `Book::display_page_number`.
- [`src/ui/toolbar.rs`](../../src/ui/toolbar.rs) — Replaced bare `.unwrap()` on constant keystroke parse with `.expect(...)`.
- [`src/main.rs`](../../src/main.rs) — Removed stale `#[allow(dead_code)]` on `enter_group`.
- [`docs/architecture.md`](../architecture.md) & [`docs/agent-handoff.md`](../agent-handoff.md) — Updated to reflect GPUI Kit `0.11.0`, `reader_state.rs`, and Phase 5 test baseline.

---

## 10. Validation Results

Executed inside `devenv shell`:
- `cargo fmt --all -- --check` — **exit code 0**
- `cargo check --all-targets` — **exit code 0**
- `cargo check --bin yomu --features x11` — **exit code 0**
- `cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `cargo test --all-targets` — **exit code 0**
  - `src/lib.rs` (`--lib`): **190 passed, 0 failed, 2 ignored**
  - `src/main.rs` (`--bin yomu`): **258 passed, 0 failed, 16 ignored**
  - **Total:** **448 active tests passing**, 0 failed, 18 ignored benchmarks.
- `cargo build --release --bin yomu` — **exit code 0**

---

## 11. Remaining Technical Debt

- **Wayland Compositor Visual Verification: UNVERIFIED** — Interactive visual inspection on a physical Wayland compositor remains required for final release sign-off.
- **Cross-Platform Physical Verification:** Windows and macOS runtime testing requires native host hardware.

---

## 12. Deferred Recommendations

- Remaining `#[allow(clippy::too_many_arguments)]` on `render_reader`, `reader_header`, `render_manga_details`, and `render_book_item`/`render_folder_item` are intentional explicit-props/callback signatures and can be bundled into callback structs only if those signatures grow further.
