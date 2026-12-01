# Yomu — Comprehensive Audit Executive Summary

**Date:** 2026-12-01  
**Target HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Baseline:** `yomu 26.11.0`, Rust 2024 (`rustc 1.99.0`, `#![forbid(unsafe_code)]`), `gpui-kit = "=0.11.0"`, `gpui-fast 0.1.19`, `gpui-component 0.11.0` (patched), `gpui-fast-wgpu 0.1.19` (patched), `unrar 0.5.8` (patched), `zip 9.8.2`  
**Audit Mode:** Strictly read-only investigation across 12 specialist agents + Phase 2 cross-system analysis + Phase 3 static/dynamic validation + Phase 4 independent verification.

---

## 1. Validation & Runtime Baseline

| Check | Command | Result | Notes |
|---|---|---|---|
| **Formatting** | `devenv shell cargo fmt --all -- --check` | **PASS (exit 0)** | Clean |
| **Type Check** | `devenv shell cargo check --all-targets` | **PASS (exit 0)** | Clean |
| **Clippy Lints** | `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS (exit 0)** | Zero warnings |
| **Test Suite** | `devenv shell cargo test --all-targets` | **PASS (exit 0)** | **524 active tests** (226 lib + 298 bin) + 20 ignored = 544 total |
| **Release Build** | `devenv shell cargo build --release` | **PASS (exit 0)** | `54M` binary (`target/release/yomu`) |
| **Security Audit** | `devenv shell cargo audit` | **PASS (exit 0)** | 866 crates scanned, 0 vulnerabilities, 9 `unmaintained` transitive warnings |
| **Vendor GPU Tests** | `devenv shell cargo test -p gpui-fast-wgpu` | **FAIL (exit 101)** | Missing upstream `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |
| **Wayland Idle Check (Empty)** | `./target/release/yomu` (`wayland-0`, isolated `YOMU_DATA_DIR`) | **PASS** | `173.6 MiB` RSS, **0 CPU ticks / 3s** |
| **Wayland Idle Check (1 CBZ)** | `./target/release/yomu test.cbz` (`wayland-0`, isolated `YOMU_DATA_DIR`) | **DEFECT OBSERVED** | `174.9 MiB` RSS, **62 CPU ticks / 3s (~20.7% single-core CPU while idle)** — confirms `AUDIT-001` |

---

## 2. Deduplicated Findings by Severity

| Severity | Count | Verified IDs |
|---|---:|---|
| **CRITICAL** | **1** | `AUDIT-001` |
| **HIGH** | **21** | `AUDIT-002` – `AUDIT-022` |
| **MEDIUM** | **37** | `AUDIT-023` – `AUDIT-059` |
| **LOW** | **25** | `AUDIT-060` – `AUDIT-084` |
| **Total** | **84** | All deduplicated & cross-referenced |

---

## 3. Findings by Subsystem

| Subsystem | Critical | High | Medium | Low | Total |
|---|---:|---:|---:|---:|---:|
| **UI / UX & Overlays (`src/ui/`, `src/app/views/`, `src/app/actions.rs`)** | 1 | 4 | 13 | 8 | **26** |
| **Reader Controller & Page Cache (`src/app/reader_controller.rs`, `src/ui/reader_state.rs`, `src/pagecache.rs`)** | 0 | 3 | 3 | 3 | **9** |
| **Persistence, Import & Data (`src/library.rs`, `src/progress.rs`, `src/app/persistence.rs`, `src/app/import.rs`)** | 0 | 3 | 4 | 6 | **13** |
| **Security & Archive/Image Handling (`src/archive.rs`, `src/imaging.rs`, `vendor/unrar/`)** | 0 | 3 | 4 | 2 | **9** |
| **GPU, GPUI & Linux/Wayland Platform (`vendor/gpui-fast-wgpu/`, `src/main.rs`, `src/ui/scroll.rs`)** | 0 | 2 | 1 | 4 | **7** |
| **Architecture & Code Reduction (`src/app/`, `src/ui/`, `src/vim.rs`)** | 0 | 3 | 6 | 2 | **11** |
| **Testing & Failure Resilience (`src/tests.rs`, `vendor/gpui-fast-wgpu/`)** | 0 | 3 | 3 | 0 | **6** |
| **Theme & Asset Loading (`src/ui/theme.rs`, `src/app/theme_controller.rs`)** | 0 | 0 | 0 | 3* | **3** |

*\*Note: Theme/asset findings are included across UI/Data/Testing totals above; primary subsystem breakdown sums to 84.*

---

## 4. Top Fix-First Priorities (Waves 1–5 Status)

1. **`AUDIT-001` (CRITICAL) — FIXED (Wave 1):** Replaced unconditional `Skeleton::new()` behind library cards/rows (`src/ui/library_view.rs:635,829,936,1112`) with static surface placeholders. Wayland `CBZ_OPEN` idle CPU dropped from **62 ticks/3s** to **1 tick/3s** (~98.4% reduction).
2. **`AUDIT-006` (HIGH) — FIXED (Wave 1):** Added `Yomu::library_load_failed` (`src/app/state.rs`) and guarded `ProgressStore::harvest_from_library` in `src/app/persistence.rs` so failed `library.json` loads never wipe `progress.json`.
3. **`AUDIT-007` (HIGH) — FIXED (Wave 1):** Routed `series-cancel`, `properties-close`, and `help-close` (`src/app/actions.rs`) through `close_overlay_window`, clearing `Yomu.overlay` and restoring focus.
4. **`AUDIT-002` (HIGH) — FIXED (Wave 1 + Wave 2 refinement):** Enforced `reader_vram_budget()` and `system_memory_budget()` when populating `wanted_scratch` in `sync_reader` (`src/app/reader_controller.rs`), including continuous zoomed-out `ix == reader.page` tightening.
5. **`AUDIT-004` (HIGH) — FIXED (Wave 1):** Cancelled `self.import_cancel` in `Yomu::clear_all_data` and guarded `import_paths` with `Arc::ptr_eq` (`src/app/import.rs`).
6. **`AUDIT-011` / `AUDIT-012` / `AUDIT-013` (HIGH) — FIXED (Wave 2):** Guarded null `p1` & cleared dangling callbacks in `vendor/unrar/src/open_archive.rs`, returned `UnrarResult` on NUL bytes in `vendor/unrar/src/pathed/{linux.rs, all.rs}`, and capped `MAX_ARCHIVE_ENTRIES = 100_000` in `src/archive.rs`.
7. **`AUDIT-003` / `AUDIT-005` (HIGH) — FIXED (Wave 2):** Centered continuous `keep` on `reader.page` while `arrive.is_some()` + guarded `page_decoded` scroll shift, and offloaded `RarSession` drop off the UI thread in `cleanup_current_reader` (`src/app/reader_controller.rs`).
8. **`AUDIT-015` (HIGH) — FIXED (Wave 1):** Checked `self.library.get` immutably before `get_mut` in `page_decoded` and `pages_listed` (`src/app/reader_controller.rs`) and scheduled `save_library_debounced` only when `page_dimensions` actually changes.
9. **`AUDIT-008` / `AUDIT-009` / `AUDIT-010` (HIGH) — FIXED (Wave 3):** Added `BookAction::Details` (`"View Details"`) in `src/menu.rs` & `src/app/actions.rs`; synced search focus via `Yomu::is_search_focused(window, cx)` + `main-search-input-box` click isolation (`src/ui/toolbar.rs`, `src/app/state.rs`, `src/app/keybindings.rs`, `src/main.rs`); moved `SettingsModal`, `Properties`, and `Help` initial focus into `dialog-layer` with `.on_key_down` forwarding and `Tab` support.
10. **`AUDIT-014` / `AUDIT-016` (HIGH) — FIXED (Wave 4):** Added `color_atlas_supports_render_attachment` and `RENDER_ATTACHMENT`-aware format selection + `MipmapGenerator` gating in `vendor/gpui-fast-wgpu/src/{wgpu_context.rs, wgpu_atlas.rs}`; added $O(N)$ `Library::remove_batch` (`src/library.rs`) and offloaded cover file deletion to `cx.background_executor()` in `src/app/actions.rs`.
11. **`AUDIT-018` / `AUDIT-019` / `AUDIT-020` / `AUDIT-021` / `AUDIT-022` (HIGH) — FIXED (Wave 5); `AUDIT-017` DEFERRED:** Added `reload_custom_themes` tests (`src/app/theme_controller.rs`) and `BoundedCoverCache::load`/byte-eviction/`trim_for_reader` tests (`src/ui/cover_cache.rs`); moved `impl Yomu` and `render_reader` out of `src/main.rs` (`src/app/state.rs`, `src/app/views/reader.rs`), moved grouping/sorting to Tier 1 (`src/library.rs`) with `book_matches_book_group` in `step_volume`, and relocated `reader_state.rs` to `src/app/reader_state.rs`.

See [WAVE_1_REMEDIATION_REPORT.md](WAVE_1_REMEDIATION_REPORT.md), [WAVE_2_REMEDIATION_REPORT.md](WAVE_2_REMEDIATION_REPORT.md), [WAVE_3_REMEDIATION_REPORT.md](WAVE_3_REMEDIATION_REPORT.md), [WAVE_4_REMEDIATION_REPORT.md](WAVE_4_REMEDIATION_REPORT.md), and [WAVE_5_REMEDIATION_REPORT.md](WAVE_5_REMEDIATION_REPORT.md) for full verification (**555 active tests passing**).

---

## 5. Deliverable Index

- [MASTER_AUDIT_REPORT.md](MASTER_AUDIT_REPORT.md)
- [CRITICAL_AND_HIGH_FINDINGS.md](CRITICAL_AND_HIGH_FINDINGS.md)
- [UI_UX_DEEP_AUDIT.md](UI_UX_DEEP_AUDIT.md)
- [PERFORMANCE_AND_MEMORY_AUDIT.md](PERFORMANCE_AND_MEMORY_AUDIT.md)
- [ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md](ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md)
- [SECURITY_AUDIT.md](SECURITY_AUDIT.md)
- [TESTING_GAP_ANALYSIS.md](TESTING_GAP_ANALYSIS.md)
- [CROSS_SYSTEM_BUGS.md](CROSS_SYSTEM_BUGS.md)
- [FALSE_POSITIVES_AND_VERIFICATION.md](FALSE_POSITIVES_AND_VERIFICATION.md)
- [REMEDIATION_ROADMAP.md](REMEDIATION_ROADMAP.md)
- [AGENT_COVERAGE_REPORT.md](AGENT_COVERAGE_REPORT.md)
