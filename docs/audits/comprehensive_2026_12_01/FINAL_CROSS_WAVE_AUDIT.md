# Yomu — Final Cross-Wave Integration & Release Readiness Audit

**Date:** 2026-12-01  
**Base HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Scope:** Independent cross-wave verification of all 5 remediation waves (`AUDIT-001`–`AUDIT-022`), cross-system regressions, code quality, performance, and release readiness.

---

## 1. Overall Release-Readiness Assessment

**Verdict:** **Conditionally Ready for Internal/Alpha Testing — Not Unconditionally Release-Ready**

All **1 Critical** and **20 of 21 High** findings are fixed (19 **VERIFIED FIXED**, 1 **PARTIALLY FIXED** on an architectural boundary `AUDIT-022`, and 1 **DEFERRED** external blocker `AUDIT-017`), with **556 active Yomu tests** + **7 `vendor/unrar` tests** passing (`0` failures) and a **96.8% reduction** in live Wayland `CBZ_OPEN` idle CPU (`62 -> 2` ticks / 3s). However, full release sign-off is gated by:
1. **`AUDIT-017` (External/Vendored Blocker):** `cargo test -p gpui-fast-wgpu` fails to compile (`rounded_clip_fixtures.rs` missing), leaving GPU atlas/device-loss/OpenGL-fallback runtime paths unexecuted.
2. **Runtime & Cross-Platform Coverage Gaps:** Interactive Wayland GUI driving (dialogs, reader gestures, `SettingsModal`) and non-Linux targets (`vendor/unrar/src/pathed/all.rs`, macOS, Windows) were not executed interactively.
3. **Deferred Backlog:** **37 Medium** (`AUDIT-023`–`AUDIT-059`) and **25 Low** (`AUDIT-060`–`AUDIT-084`) findings remain open, including `AUDIT-026` (`covers_dir` background mutex / re-import cover race).

---

## 2. Critical & High Findings Verification Table (`AUDIT-001`–`AUDIT-022`)

| ID | Severity | Classification | Concrete Verification References |
|---|---|---|---|
| `AUDIT-001` | CRITICAL | **VERIFIED FIXED** | `src/ui/library_view.rs` (zero `Skeleton` usage); `src/main.rs:138-171`; `src/app/state.rs:1028-1073`; live Wayland idle `2` ticks / 3s (`CBZ_OPEN`). *(Note: `src/ui/details.rs:129` still uses `Skeleton::new()` when `!cover_available`.)* |
| `AUDIT-002` | HIGH | **VERIFIED FIXED** | `src/app/reader_controller.rs` (`sync_reader`, `try_push_wanted`, `visible_continuous` `ix == reader.page` tightening). |
| `AUDIT-003` | HIGH | **VERIFIED FIXED** | `src/app/reader_controller.rs` (`sync_reader` `arrive.is_some()` `keep` centering, `page_decoded` `arrive.is_none()` scroll-shift guard). |
| `AUDIT-004` | HIGH | **VERIFIED FIXED** | `src/app/import.rs:124-142` (`clear_all_data` cancels `import_cancel` + resets `library_load_failed = false`), `import_paths` `Arc::ptr_eq` guards. |
| `AUDIT-005` | HIGH | **VERIFIED FIXED** | `src/app/reader_controller.rs:305-326` (`cleanup_current_reader` drops `rar_session` on `"rar-session-drop"` thread). |
| `AUDIT-006` | HIGH | **VERIFIED FIXED** | `src/app/state.rs:281-284`, `src/app/persistence.rs:37-43, 66-68, 229-235` (`library_load_failed` guards `harvest_from_library`). |
| `AUDIT-007` | HIGH | **VERIFIED FIXED** | `src/app/state.rs:1177-1195` (`close_overlay_window`), `src/app/actions.rs:272-279, 603-610, 675-682`. |
| `AUDIT-008` | HIGH | **VERIFIED FIXED** | `src/menu.rs:22, 102` (`BookAction::Details`), `src/app/actions.rs:137, 343-349, 519-521`. |
| `AUDIT-009` | HIGH | **VERIFIED FIXED** | `src/app/state.rs:636-640` (`is_search_focused`), `src/ui/toolbar.rs:127-135` (`main-search-input-box` click isolation), `src/app/keybindings.rs:126-153`. |
| `AUDIT-010` | HIGH | **VERIFIED FIXED** | `src/main.rs:84-101` (`SettingsModal`), `src/app/state.rs:1229-1234`, `src/app/actions.rs:554-590, 633-670`, `src/app/keybindings.rs:221-233`. *(Minor: `confirm_accept` `back_to_settings` focuses `self.focus_handle` rather than `SettingsModal`.)* |
| `AUDIT-011` | HIGH | **VERIFIED FIXED** | `vendor/unrar/src/open_archive.rs:43-49, 708-754` (`CallbackGuard`, `p1 == 0` guards). |
| `AUDIT-012` | HIGH | **VERIFIED FIXED** | `vendor/unrar/src/pathed/{linux.rs, all.rs}`, `vendor/unrar/src/open_archive.rs:237-248, 501, 511`. |
| `AUDIT-013` | HIGH | **VERIFIED FIXED** | `src/archive.rs:22, 214, 224, 250, 521, 866` (`MAX_ARCHIVE_ENTRIES = 100_000`). |
| `AUDIT-014` | HIGH | **VERIFIED FIXED** | `vendor/gpui-fast-wgpu/src/wgpu_context.rs:24, 316-319, 434-437, 713-771`, `wgpu_atlas.rs:61-90, 123-137, 227-265, 522-529`. |
| `AUDIT-015` | HIGH | **VERIFIED FIXED** | `src/app/reader_controller.rs:221-238, 2033-2043, 2075-2077` (`pages_listed`, `page_decoded`). |
| `AUDIT-016` | HIGH | **VERIFIED FIXED** | `src/library.rs:1843-1872` (`Library::remove_batch`), `src/progress.rs:148-162` (`ProgressStore::remove_batch`), `src/app/actions.rs:821-876`. |
| `AUDIT-017` | HIGH | **DEFERRED** | `vendor/gpui-fast-wgpu/src/fast/layers/{tests.rs:122-124, rounded_clip_texture_tests.rs:7-8}` (missing upstream `rounded_clip_fixtures.rs`). |
| `AUDIT-018` | HIGH | **VERIFIED FIXED** | `src/app/theme_controller.rs:162-195, 265-388`, `src/ui/theme.rs:340-345`. |
| `AUDIT-019` | HIGH | **VERIFIED FIXED** | `src/ui/cover_cache.rs:125-205, 265-284, 303-520` (`load`, `make_room`, `trim_for_reader`). |
| `AUDIT-020` | HIGH | **VERIFIED FIXED (Incremental)** | `src/main.rs` (539 lines, zero `impl Yomu`), `src/app/state.rs`, `src/app/views/reader.rs` (188 lines). |
| `AUDIT-021` | HIGH | **VERIFIED FIXED** | `src/library.rs:1900-2100` (`GroupKey::from_book`, `directory_groups`, `book_belongs_to_group`, `book_matches_book_group`, `sort_groups`), `src/app/reader_controller.rs:355-380`. |
| `AUDIT-022` | HIGH | **PARTIALLY FIXED** | `src/app/reader_state.rs` relocated to Tier 3 (`src/app/mod.rs`), but `src/ui/reader.rs:1042` still imports `crate::app::reader_state::Reader` (Tier 2 -> Tier 3 type reference). |

---

## 3. Cross-Wave Regressions Discovered & Fixes Applied

1. **Cross-Wave Bug Fixed (`AUDIT-004` + `AUDIT-006`):** `Yomu::clear_all_data` (`src/app/import.rs:141`) did not reset `self.library_load_failed = false`, leaving `ProgressStore::harvest_from_library` permanently disabled for the rest of the session after a startup load error + "Reset Everything". Fixed with `self.library_load_failed = false;` and verified by `app::persistence::tests::test_clear_all_data_resets_library_load_failed_and_restores_harvesting`.
2. **Code Duplication Removed (`AUDIT-021`):** Extracted `GroupKey::from_book` in `src/library.rs` to eliminate 3× duplicated series normalization + parent-directory fallback across `directory_groups`, `book_belongs_to_group`, and `book_matches_book_group`.
3. **Stale Comment Fixed (`AUDIT-022`):** Updated `src/ui/reader.rs:1` doc comment to reflect that `reader_state` moved out of `src/ui/reader.rs`.
4. **Remaining Low-Likelihood Cross-Wave Observations (Unchanged):**
   - `remove_covers_background` (`src/app/actions.rs:864-876`) runs detached without a `covers_dir` mutex against immediate re-import of the same book path (ties to deferred `AUDIT-026`).
   - `confirm_accept` (`src/app/actions.rs:808-811`) with `back_to_settings == true` focuses `self.focus_handle` rather than `SettingsModal`'s `focus_handle`.

---

## 4. Validation & Performance Measurements

- **`devenv shell cargo fmt --all -- --check`:** exit `0`
- **`devenv shell cargo check --all-targets`:** exit `0`
- **`devenv shell cargo clippy --all-targets --all-features -- -D warnings`:** exit `0`
- **`devenv shell cargo test --all-targets`:** exit `0` — **230 lib passed** (2 ignored, `7.89s`) + **326 bin passed** (18 ignored, `19.76s`) = **556 active tests passed** (0 failed, 20 ignored, 576 total)
- **`devenv shell cargo test --manifest-path vendor/unrar/Cargo.toml --lib`:** exit `0` — **7 passed**, 0 failed
- **`devenv shell cargo build --release`:** exit `0` (`2m 32s`)
- **`devenv shell cargo test -p gpui-fast-wgpu --no-run`:** exit `101` (pre-existing missing `rounded_clip_fixtures.rs`)
- **Live Wayland Idle CPU (`wayland-0`, `./target/release/yomu`):**
  - `EMPTY_LIB`: **0 CPU ticks / 3s**, `173,444 kB` RSS (baseline: `0` ticks / 3s, `173,632 kB`)
  - `CBZ_OPEN`: **2 CPU ticks / 3s**, `175,180 kB` RSS (baseline: `62` ticks / 3s, `174,884 kB`)

*(Cover-cache byte bounds, reader scratch-page budgets, large batch removal $O(N)$ scaling, and async `RarSession` drop are verified by deterministic unit/UI tests and code inspection; no standalone release microbenchmarks were re-run in this phase.)*
