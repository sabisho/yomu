# Yomu — False Positives, Nuances, and Independent Verification Log

This document records the Phase 4 independent verification of all Critical and High findings, plus prior-audit claims that were **rejected**, **partially resolved**, or **downgraded** upon inspecting `HEAD` (`b5a740d`).

---

## 1. Prior Audit Findings Verified as Already Fixed / Obsolete

| Prior Claim | Source / Date | Verification at `HEAD` (`b5a740d`) |
|---|---|---|
| **`UX-2`: No Next/Previous Volume Navigation** | `PRODUCT_UX_AUDIT_REPORT.md` | **FIXED** in `9ef3be0` via `step_volume` (`[` / `]`, `src/app/reader_controller.rs:347-467`). Remaining minor gaps (`AUDIT-027` cancel token, `AUDIT-021` series case parity) are newly filed. |
| **`UX-3`: `?` Help Overlay Hardcoded to Vim** | `PRODUCT_UX_AUDIT_REPORT.md` | **FIXED** in `9ef3be0` via `help_sections(vim_mode)` (`src/ui/overlays.rs:188`). Remaining gaps (`AUDIT-007` close button, `AUDIT-043` height clip) are newly filed. |
| **`UX-4`: Details View Has No `ComicInfo.xml` Parsing** | `PRODUCT_UX_AUDIT_REPORT.md` | **FIXED** in `9ef3be0` via `read_comic_info` / `parse_comic_info_xml` (`src/archive.rs`, `src/library.rs`). |
| **`P1` (Medium): `parse_comic_info_xml` Drops Whitespace-Padded CDATA & Aborts on Unclosed Tag** | `FINAL_INTEGRATED_AUDIT_REPORT.md` | **FIXED** in `src/library.rs:394-415` (now trims `raw_val` before CDATA check and skips unclosed tags). |
| **`P2` (Low): `MainView::Downloads` Missing Keyboard Shortcuts** | `FINAL_INTEGRATED_AUDIT_REPORT.md` | **OBSOLETE / FALSE POSITIVE** — No `MainView::Downloads` variant exists in `src/ui/sidebar.rs` or `src/app/views/`. |
| **`P2` (Low): Stale `LibraryRowCache` Before Re-Render** | `FINAL_INTEGRATED_AUDIT_REPORT.md` | **FIXED** in `9ef3be0` via `ensure_library_nav_rows()` (`src/app/views/library.rs:737-793`). |

---

## 2. Phase 4 Independent Verification Results (16 Critical/High Claims)

All 16 Critical/High claims were independently verified by a separate reviewer against `HEAD` (`b5a740d`):

| ID | Original Claim | Verdict | Verified Nuances |
|---|---|---|---|
| `AUDIT-001` (`PERF-01`) | `Skeleton::new()` causes 60–240 Hz idle loop | **CONFIRMED** | `src/ui/details.rs:129` only renders `Skeleton::new()` when `!cover_available`; `src/ui/library_view.rs:635,829,936,1112` renders it unconditionally behind every card/row. Empirically confirmed on Wayland (`62` CPU ticks/3s idle with 1 CBZ vs `0` ticks empty). |
| `AUDIT-002` (`BUG-01`/`MEM-01`) | Infinite decode/evict thrashing in `sync_reader` | **CONFIRMED** | Verified `plan_eviction_with_keep` evicts inside `keep` while `wanted_scratch` unconditionally re-queues `keep` and `sync_key` invalidates on `images_len`/`pending_len`. |
| `AUDIT-003` (`BUG-02`) | Continuous `arrive` stuck at `off.1 = 0.0` | **CONFIRMED** | Background `probe_pages_dimensions` usually unsticks `settle` eventually, unless probing is slow/cancelled/fails; meanwhile `sync_reader` wastes slots on `0..`. |
| `AUDIT-004` (`CONC-01`/`DATA-02`) | `clear_all_data` omits `import_cancel` | **CONFIRMED** | Exact call chain verified in `src/app/import.rs:120-176`. |
| `AUDIT-005` (`CONC-02`/`MEM-07`) | `RarSession::drop` joins on UI thread | **CONFIRMED** | Triggers when `Reader` holds the last strong `Arc<RarSession>` during `cleanup_current_reader`. |
| `AUDIT-006` (`DATA-01`) | Failed `Library` load + `harvest_from_library` wipes `progress.json` | **CONFIRMED** | `ProgressStore` has `verified_on_disk = true` on load, so `harvest_from_library(&empty_lib)` overwrites `progress.json`. |
| `AUDIT-007` (`GPUI-01`) | `window.close_dialog(cx)` skips `on_close` | **CONFIRMED** | Verified in `vendor/gpui-component/src/root.rs:464-470` and `dialog.rs:774`. |
| `AUDIT-008` (`UI-01`) | `MangaDetails` unreachable from Library/Hero/Menu | **CONFIRMED** | Only wired to `queue-item` in `src/ui/continue_reading.rs:303-305`. |
| `AUDIT-009` (`UI-02`/`GPUI-03`) | Search input click desyncs `search_active` | **CONFIRMED** | Missing `InputEvent::Focus`/`Blur` + root `on_mouse_down` `deactivate_search`. |
| `AUDIT-010` (`UI-03`/`GPUI-02`) | Dialog focus pinned to `Yomu`, destructive `Enter`, `dialog-layer` loses keys | **CONFIRMED** | Verified in `root.rs:334-339`, `actions.rs`, and `keybindings.rs:32-43`. |
| `AUDIT-011` (`SEC-01`) | `vendor/unrar` null `p1` UB & dangling callback | **CONFIRMED** | Verified in `vendor/unrar/src/open_archive.rs:505-510, 717-727, 739-745`. |
| `AUDIT-012` (`SEC-02`) | `vendor/unrar` NUL-byte panic in `pathed::construct` | **CONFIRMED** | Verified `.unwrap()` / `.expect(...)` in `pathed/linux.rs:7-9` & `all.rs:7-9`. |
| `AUDIT-013` (`SEC-03`) | Unbounded archive entry count in `archive.rs` | **CONFIRMED** | Verified no entry cap in `list_zip_pages`, `list_rar_pages`, `known_positions`. |
| `AUDIT-014` (`PLAT-02`) | `select_color_texture_format` omits `RENDER_ATTACHMENT` | **CONFIRMED** | Verified in `wgpu_context.rs:701-702` & `wgpu_atlas.rs:248-252, 508-511`. |
| `AUDIT-015` (`PERF-02`/`DATA-03`) | `page_decoded` bumps `mutation_seq` & skips `save_library_debounced` | **CONFIRMED** | Verified `get_mut` precedes `!= Some(&orig)` check at `reader_controller.rs:1882`. |
| `AUDIT-016` (`PERF-03`/`CONC-05`) | Batch removal $O(M \cdot N)$ + $4M$ sync `unlink`s | **CONFIRMED** | Verified in `actions.rs:782-790` & `library.rs:156-164, 1827-1837`. |
| `AUDIT-017`, `018`, `019` (`TEST-01,03,05`) | Missing GPU tests, theme reload tests, cover cache byte/trim tests | **CONFIRMED** | All three gaps verified against `src/tests.rs` & `vendor/gpui-fast-wgpu`. |

---

## 3. Theoretical / Rejected Optimizations
- Double header probe in `request_page` (<10 µs vs 5–50 ms decode): **Excluded** (negligible ROI).
- `detect_archive_format` open before `checkout_archive`: **Excluded** (runs once per `open_book`).
- Uninitialized `vec!` in `luma_to_bgra`/`rgb_to_bgra`: **Rejected** (requires `unsafe`, violates `#![forbid(unsafe_code)]`).
- `Cargo.toml` unused dependencies: **Rejected** (all declared dependencies are actively used).
