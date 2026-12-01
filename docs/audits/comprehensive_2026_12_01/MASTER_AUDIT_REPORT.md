# Yomu — Master Comprehensive Audit Report

**Date:** 2026-12-01  
**Target:** `/home/sabisho/Projects/yomu` at `HEAD` (`b5a740d59305b19cfb522d1922cf1d3783ea0b31`)  
**Methodology:** Phase 0 Baseline → Phase 1 (12 Parallel Read-Only Specialist Agents) → Phase 2 (10 Cross-System Interaction Passes) → Phase 3 (Static & Live Wayland Dynamic Validation) → Phase 4 (Independent Verification).

---

## 1. Executive Assessment

Yomu (`26.11.0`, Rust 2024, `#![forbid(unsafe_code)]`, `gpui-kit = "=0.11.0"`, `gpui-fast 0.1.19`) has a strong core engineering foundation: zero `unsafe` in `src/`, resilient atomic JSON persistence (`library.json` v3 + `progress.json` v1), bounded `DecodeAdmissionController`, `BoundedCoverCache`, `v_virtual_list` virtualization, `RarSession` worker confinement, and standalone mipmapped page textures in `vendor/gpui-fast-wgpu`.

However, this audit uncovered **84 deduplicated, verified findings**:
- **1 CRITICAL (`AUDIT-001`):** Unconditional `Skeleton::new()` behind every library card/row combined with `cx.set_reduce_motion(false)` forces GPUI into a permanent 60–240 Hz idle render loop, empirically measured at **62 CPU ticks / 3s (~20.7% single-core CPU)** on live Wayland with 1 book open vs `0` ticks when empty.
- **21 HIGH (`AUDIT-002`–`AUDIT-022`):** Including an infinite decode/evict thrashing loop in `sync_reader`, continuous-mode `arrive` stalling when `orig_sizes[page]` is `None`, `clear_all_data` failing to cancel active imports, `RarSession::drop` joining on the UI thread, `progress.json` being wiped when `library.json` fails to load, dialog footer Close buttons soft-locking `Yomu.overlay`, `MangaDetails` being unreachable from Library/Hero/menus, search input focus desync, dialog `Tab`/destructive-`Enter`/`dialog-layer` key loss, `vendor/unrar` FFI null-pointer UB / dangling callbacks / NUL-byte panics, unbounded archive entry counts, `gpui-fast-wgpu` OpenGL `RENDER_ATTACHMENT` mismatch, `page_decoded` unconditionally bumping `mutation_seq` while failing to save lazy CBR dimensions, $O(M \cdot N)$ + $4M$ sync `unlink` batch removal, 3 high-priority testing gaps, and 3 Tier-boundary architecture issues.
- **37 MEDIUM (`AUDIT-023`–`AUDIT-059`)** and **25 LOW (`AUDIT-060`–`AUDIT-084`)** across correctness, concurrency, performance, memory, UI/UX, security, Wayland/platform, architecture, dead code (~380+ LOC removable), and test coverage.

---

## 2. Consolidated Master Finding Index

### Critical (1) & High (21)
Full details, call chains, reproduction steps, and regression tests are in [CRITICAL_AND_HIGH_FINDINGS.md](CRITICAL_AND_HIGH_FINDINGS.md).
- `AUDIT-001` (**CRITICAL — FIXED**): Infinite 60–240 Hz idle render loop via `Skeleton::new()` (`src/ui/library_view.rs:635,829,936,1112`).
- `AUDIT-002` (**HIGH — FIXED**): Infinite decode/evict thrashing loop in `sync_reader` (`src/app/reader_controller.rs:1544-1723`).
- `AUDIT-003` (**HIGH — FIXED**): Continuous mode `arrive` stuck at `off.1 = 0.0` when `orig_sizes[page]` is `None` (`src/app/reader_controller.rs:1416-1432`, `src/ui/reader_state.rs:536-555`).
- `AUDIT-004` (**HIGH — FIXED**): `clear_all_data` does not cancel `import_cancel` (`src/app/import.rs:120-176`).
- `AUDIT-005` (**HIGH — FIXED**): `RarSession::drop` calls `handle.join()` on UI thread (`src/archive.rs:605-612`, `reader_controller.rs:302-318`).
- `AUDIT-006` (**HIGH — FIXED**): Failed `Library::load_metadata` + `harvest_from_library` wipes `progress.json` (`src/app/state.rs:273-281`, `persistence.rs:37-41`).
- `AUDIT-007` (**HIGH — FIXED**): Footer `window.close_dialog(cx)` skips `Dialog::on_close`, soft-locking `Yomu.overlay` (`src/app/actions.rs:269-273, 566-570, 617-622`).
- `AUDIT-008` (**HIGH — FIXED**): `MangaDetails` unreachable from Library, Hero, and context menus (`src/app/views/continue_reading.rs:278-285`, `src/menu.rs:59-119`).
- `AUDIT-009` (**HIGH — FIXED**): Clicking `main-search-input` desyncs `search_active` & steals focus (`src/app/state.rs:390-403`, `src/main.rs:999-1006`).
- `AUDIT-010` (**HIGH — FIXED**): Modal dialogs pin focus to `Yomu`, auto-confirm destructive `Enter`, and lose shortcuts on click (`src/app/actions.rs`, `keybindings.rs:17-80`).
- `AUDIT-011` (**HIGH — FIXED**): Potential UB on null `p1` & dangling stack callbacks in `vendor/unrar/src/open_archive.rs`.
- `AUDIT-012` (**HIGH — FIXED**): Panic on NUL bytes in paths at `vendor/unrar/src/pathed/`.
- `AUDIT-013` (**HIGH — FIXED**): Unbounded archive entry count & `RarSession::known_positions` exhaustion (`src/archive.rs:206-242, 396`).
- `AUDIT-014` (**HIGH — FIXED**): `select_color_texture_format` omits `RENDER_ATTACHMENT` check required by `MipmapGenerator` (`vendor/gpui-fast-wgpu`).
- `AUDIT-015` (**HIGH — FIXED**): `page_decoded` unconditionally bumps `mutation_seq` and omits `save_library_debounced` (`src/app/reader_controller.rs:1879-1886`).
- `AUDIT-016` (**HIGH — FIXED**): Batch removal is $O(M \cdot N)$ with $4M$ sync `unlink` syscalls on UI thread (`src/app/actions.rs:758-795`).
- `AUDIT-017` (**HIGH — DEFERRED**): `gpui-fast-wgpu` tests fail to compile (`rounded_clip_fixtures.rs` missing).
- `AUDIT-018` (**HIGH — FIXED**): `reload_custom_themes` has zero test coverage.
- `AUDIT-019` (**HIGH — FIXED**): `BoundedCoverCache::load`, byte-budget eviction, and `trim_for_reader` untested.
- `AUDIT-020` (**HIGH — FIXED (Incremental)**): Monolithic `Yomu` (~108 fields across 13 `impl Yomu` files).
- `AUDIT-021` (**HIGH — FIXED**): Inverted tier dependency: grouping/sorting in `src/ui/library_view.rs`, duplicated with drift in `step_volume`.
- `AUDIT-022` (**HIGH — PARTIALLY FIXED**): `Reader` session state relocated to `src/app/reader_state.rs`, though `src/ui/reader.rs:1042` still references `crate::app::reader_state::Reader`.

### Medium (37) & Low (25)
Detailed by domain in:
- [UI_UX_DEEP_AUDIT.md](UI_UX_DEEP_AUDIT.md): `AUDIT-023`, `AUDIT-025`, `AUDIT-041`–`AUDIT-053`, `AUDIT-077`–`AUDIT-083`
- [PERFORMANCE_AND_MEMORY_AUDIT.md](PERFORMANCE_AND_MEMORY_AUDIT.md): `AUDIT-030`–`AUDIT-035`, `AUDIT-063`, `AUDIT-069`, `AUDIT-070`
- [ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md](ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md): `AUDIT-036`–`AUDIT-040`, `AUDIT-054`–`AUDIT-056`, `AUDIT-072`, `AUDIT-073`, `AUDIT-084`
- [SECURITY_AUDIT.md](SECURITY_AUDIT.md): `AUDIT-028`–`AUDIT-030`, `AUDIT-067`, `AUDIT-068`
- [TESTING_GAP_ANALYSIS.md](TESTING_GAP_ANALYSIS.md): `AUDIT-057`–`AUDIT-059`
- [CROSS_SYSTEM_BUGS.md](CROSS_SYSTEM_BUGS.md): Cross-subsystem interaction chains
- Additional Medium/Low items: `AUDIT-024` (stale `ReaderSyncKey` on layout/cover/override), `AUDIT-026` (`covers_dir` race), `AUDIT-027` (`step_volume` cancel token), `AUDIT-060` (continuous `settle()` short final page), `AUDIT-061` (context menu `missing_book_ids` race), `AUDIT-062` (`request_quit` vs detached import), `AUDIT-064` (cancelled import cover orphan), `AUDIT-065` (failed startup `progress.json` migration retry), `AUDIT-066` (`reader_initialized` `missing_book_ids`), `AUDIT-071` (static `reader-page-error` `ElementId`), `AUDIT-074` (concurrent XDG portal dialogs), `AUDIT-075` (`on_library_pinch` reset), `AUDIT-076` (`Super + Scroll` zoom on Linux).

---

## 3. Specialized Deliverable Suite

1. [AUDIT_SUMMARY.md](AUDIT_SUMMARY.md) — Executive metrics, validation baseline, and top priorities.
2. [CRITICAL_AND_HIGH_FINDINGS.md](CRITICAL_AND_HIGH_FINDINGS.md) — All 22 Critical & High findings with exact locations and fixes.
3. [UI_UX_DEEP_AUDIT.md](UI_UX_DEEP_AUDIT.md) — Screen-by-screen UI/UX & accessibility review.
4. [PERFORMANCE_AND_MEMORY_AUDIT.md](PERFORMANCE_AND_MEMORY_AUDIT.md) — CPU, allocation, I/O, and memory/VRAM lifecycle analysis.
5. [ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md](ARCHITECTURE_AND_CODE_QUALITY_AUDIT.md) — Tier boundaries, coupling, and ~380+ LOC dead-code reduction.
6. [SECURITY_AUDIT.md](SECURITY_AUDIT.md) — Untrusted archive/image/metadata & FFI security audit.
7. [TESTING_GAP_ANALYSIS.md](TESTING_GAP_ANALYSIS.md) — Missing regression/stress tests and flaky test hygiene.
8. [CROSS_SYSTEM_BUGS.md](CROSS_SYSTEM_BUGS.md) — Multi-subsystem interaction bugs (Phase 2).
9. [FALSE_POSITIVES_AND_VERIFICATION.md](FALSE_POSITIVES_AND_VERIFICATION.md) — Prior-audit status & Phase 4 verification log.
10. [REMEDIATION_ROADMAP.md](REMEDIATION_ROADMAP.md) — 5-wave dependency-aware fix plan.
11. [AGENT_COVERAGE_REPORT.md](AGENT_COVERAGE_REPORT.md) — Agent coverage, checks executed, and runtime limitations.
