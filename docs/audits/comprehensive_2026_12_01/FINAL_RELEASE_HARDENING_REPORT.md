# Yomu — Final Release Hardening Report

**Date:** 2026-12-01  
**Base HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Scope:** Narrowly scoped release-hardening pass for `AUDIT-001` (remaining `Skeleton::new()`), `AUDIT-022` (bidirectional `app`/`ui` reader boundary), and `AUDIT-026` (background cover deletion vs concurrent re-import).

---

## 1. `AUDIT-001` — Remaining `Skeleton` Rendering (**FIXED**)

- **Findings:** `rg -n "Skeleton" src/` identified one remaining `Skeleton::new().size_full()` usage in [details.rs](file:///home/sabisho/Projects/yomu/src/ui/details.rs#L129) inside the `!props.cover_available` fallback branch. Because `details_cover_available` stays `false` indefinitely for books with missing/corrupt/unextractable covers and `cx.set_reduce_motion(false)` is permanently enforced, `Skeleton::render`'s unconditional repeating animation would spin a perpetual 60–240 Hz render loop whenever `MangaDetails` is open on such a book.
- **Fix:** Replaced `Skeleton::new().size_full()` in [details.rs](file:///home/sabisho/Projects/yomu/src/ui/details.rs#L129) with a static surface placeholder `div().size_full().bg(with_alpha(colors.surface, 0.5))` (preserving the `IconName::BookOpen` fallback) and removed the unused `Skeleton` import. Zero `Skeleton` usages remain anywhere in `src/`.
- **Regression Test:** `ui::details::tests::test_details_view_fallback_constructs_without_skeleton`.

---

## 2. `AUDIT-022` — Reader Architecture Boundary (**FIXED — Cycle Eliminated**)

- **Architectural Decision:** `src/app/reader_state.rs` (Tier 3) previously imported `{Drag, Outgoing, OutgoingSecond, Page}` from `src/ui/reader.rs` (Tier 2), while `src/ui/reader.rs` imported `Reader` from `src/app/reader_state.rs`, forming a bidirectional module dependency cycle.
- **Fix:** Moved `Page`, `OutgoingSecond`, `Outgoing`, and `Drag` (plain session-owned data structs used only by `Reader` and `reader_controller.rs`) from [ui/reader.rs](file:///home/sabisho/Projects/yomu/src/ui/reader.rs) into [app/reader_state.rs](file:///home/sabisho/Projects/yomu/src/app/reader_state.rs#L22-L58), and updated imports in [reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs#L24-L26) and [tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs#L15). `src/app/reader_state.rs` now has **zero** `crate::ui::*` imports, eliminating the cycle without inventing speculative `ReaderViewModel` trait/struct abstractions.
- **Justified One-Way Borrow:** `src/ui/reader.rs` retains `pub use crate::app::reader_state::Reader;` as a read-only `&'a Reader` view borrow into `ReaderProps<'a>` to avoid duplicating ~25 read-only fields/helpers across layers.

---

## 3. `AUDIT-026` — Background Cover Deletion vs Concurrent Re-import (**FIXED**)

- **Concurrency Analysis:** Removing book `B` scheduled `remove_covers_background` (`cx.background_executor()`), while immediately re-importing the same path scheduled `import_paths` (`cx.background_executor()`). Because `book.id` is deterministic from path hash and both tasks ran concurrently on the executor pool without ordering, `remove_covers_background` could execute after `import_paths` generated `B`'s new cover and delete it.
- **Fix:**
  - Added lock-free `cover_op_seq: Arc<AtomicU64>` and background-only `cover_import_epochs: Arc<Mutex<HashMap<String, u64>>>` to `Yomu` ([state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs#L180-L181)).
  - In `remove_covers_background` ([actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs#L864-L895)), increments `cover_op_seq` wait-free on the UI thread (`delete_seq`) and delegates to `Yomu::remove_covers_with_epoch_guard`, which skips `dirs.remove_book_covers(id)` if `epochs.get(id) > Some(&delete_seq)`. Also invalidates cached cover size (`self.invalidate_cover_cache_size()`) in `remove_books_domain`.
  - In `import_paths` ([import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs#L233-L253)), increments `cover_op_seq` wait-free on the UI thread (`import_seq`) and calls `Yomu::record_reimported_cover_epoch` per imported book on the background thread, recording `import_seq` under `cover_import_epochs` and ensuring the cover exists via `library::ensure_covers_for_jobs` (fast `exists()` no-op unless an earlier delete raced mid-scan).
- **Regression Test:** `app::actions::tests::test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover` (deterministically tests the 5-step remove → immediate re-import → stale delete → subsequent delete sequence).

---

## 4. Files Changed

- [src/ui/details.rs](file:///home/sabisho/Projects/yomu/src/ui/details.rs) — removed remaining `Skeleton::new()`, added `test_details_view_fallback_constructs_without_skeleton`.
- [src/app/reader_state.rs](file:///home/sabisho/Projects/yomu/src/app/reader_state.rs) — moved `Page`, `OutgoingSecond`, `Outgoing`, `Drag` into Tier 3; removed `crate::ui::reader` import.
- [src/ui/reader.rs](file:///home/sabisho/Projects/yomu/src/ui/reader.rs) — removed `Page`/`Outgoing`/`OutgoingSecond`/`Drag` definitions.
- [src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs) & [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs) — updated `Page`/`Outgoing`/`Drag` imports to `crate::app::reader_state`.
- [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs) — added `cover_op_seq` and `cover_import_epochs` fields on `Yomu`.
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs) — added `remove_covers_with_epoch_guard`, `invalidate_cover_cache_size()`, and `test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover`.
- [src/app/import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs) — wired `import_seq` and `record_reimported_cover_epoch` in `import_paths`.

---

## 5. Full Validation Results

- `devenv shell cargo fmt --all -- --check`: exit `0`
- `devenv shell cargo check --all-targets`: exit `0`
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings`: exit `0`
- `devenv shell cargo test --all-targets`: exit `0`:
  - `src/lib.rs`: **230 passed**, 0 failed, 2 ignored (`7.62s`)
  - `--bin yomu` (`src/main.rs`): **328 passed**, 0 failed, 18 ignored (`19.49s`)
  - Total active Yomu tests: **558 passed**, 0 failed, 20 ignored (**578 total**)
- `devenv shell cargo build --release`: exit `0` (`Finished release profile [optimized] target(s) in 2m 09s`)

---

## 6. Remaining Release Blockers & Git Status

- **Remaining Blockers:**
  - `AUDIT-017`: `devenv shell cargo test -p gpui-fast-wgpu` remains blocked by missing upstream `vendor/gpui-fast-wgpu/src/fast/layers/../../../../gpui/src/fast/rounded_clip_fixtures.rs` (untouched per rules).
  - Interactive Wayland GUI driving and non-Linux platform builds (`vendor/unrar/src/pathed/all.rs`, macOS, Windows) remain unexecuted interactively.
- **Git Status:** `main...origin/main` at `b5a740d` with **29 modified/renamed tracked files** (`3761 insertions(+), 1242 deletions(-)`), plus untracked `docs/audits/comprehensive_2026_12_01/` and `src/app/views/reader.rs`. No commits, resets, or discards were performed.
