# Yomu — Final Release-Readiness Report

**Date:** 2026-12-01  
**Version / Baseline:** `yomu 26.11.0`, Rust 2024 (`#![forbid(unsafe_code)]`), `gpui-kit = "=0.11.0"`, `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (local patch), `wgpu 30.0.1`, `unrar 0.5.8` (local patch), `zip 9`, `tikv-jemallocator = "0.7.0"` (Linux GNU).  
**Scope:** Read-only final engineering and release-readiness audit following GPU Optimization Phases A–F, Product UX Phases G.1–G.3, and Audit Remediation Stages 1–2.

---

## 1. Executive Verdict

**Verdict: Ready with documented limitations**

Yomu's core domain, persistence, archive security, memory/GPU texture lifecycle, and keyboard/reader workflows are verified by 524 passing unit and UI integration tests under `#![forbid(unsafe_code)]` with zero compiler or strict Clippy warnings and a clean release build. All P1 and P2 code defects identified in [FINAL_INTEGRATED_AUDIT_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_INTEGRATED_AUDIT_REPORT.md) have been remediated and regression-tested in Stages 1–2.

Release qualification carries explicit documented limitations because live interactive Wayland GUI input/screenshots (`wtype`/`ydotool`/`grim` absent), live driver VRAM/scanout telemetry (`vulkaninfo`/`perf` absent), fractional HiDPI/iGPU fallback, non-Linux runtimes (Windows/macOS), and isolated `gpui-fast-wgpu` unit-test compilation (missing upstream `rounded_clip_fixtures.rs`) could not be verified in this environment.

---

## 2. Verified Completed Remediations

| Finding | Source Location | Status | Verification Evidence |
|---|---|---|---|
| **P1: `ComicInfo.xml` CDATA whitespace & malformed-tag recovery** | `src/library.rs` (`parse_comic_info_xml`, `find_closing_tag`) | **Complete** | Trims surrounding whitespace before `<![CDATA[...]]>` detection, extracts multiline/padded CDATA with XML-like characters, matches `</tag >` with optional whitespace, and skips unclosed/malformed optional tags without discarding valid sibling fields. Verified by `library::tests::comic_info_xml_cdata_whitespace_and_malformed_tag_recovery`. |
| **P2: Case-insensitive `series` matching in volume switching** | `src/app/reader_controller.rs` (`step_volume`) | **Complete** | Uses `eq_ignore_ascii_case`, matching `Library::add` normalization while preserving parent-dir fallback when `series` is unset and never jumping to unrelated series. Verified by `tests::test_stage1_step_volume_mixed_case_missing_prev_and_texture_cleanup`. |
| **P2: Missing/unreadable adjacent-volume preflight** | `src/app/reader_controller.rs` (`step_volume`) | **Complete** | Probes `std::fs::metadata` and `archive::list_pages_with_format` off the UI thread before saving progress or calling `open_book`/`cleanup_current_reader`. Missing/unreadable targets show a toast and preserve active book, reader state, textures, and page index. Verified by `tests::test_phase_g2_reader_next_prev_volume_and_boundaries` and `tests::test_stage1_step_volume_mixed_case_missing_prev_and_texture_cleanup`. |
| **P2: Stale `LibraryRowCache` reads on immediate navigation** | `src/ui/library_view.rs` (`is_logically_valid`, `is_valid`), `src/app/views/library.rs` (`ensure_library_nav_rows`, `library_nav_items`) | **Complete** | `library_nav_items()` refreshes logical rows in-place when `is_logically_valid` is false (group entry/exit, search, sort, mutation) while skipping rebuilds when already valid. Verified by `tests::test_stage2_library_row_cache_immediate_nav_after_mutations`. |
| **P3: Stale focus & `nav_history` after book removal** | `src/app/actions.rs` (`remove_books_domain`, `reconcile_focus_after_removal`, `prune_nav_history`) | **Complete** | Preserves valid focus on unrelated removals, relocates focus to an adjacent visible item if the focused book/group disappears, clears to `None` when empty, and prunes deleted `Details`/empty `Group` entries from `nav_history`. Verified by `tests::test_stage2_removal_relocates_or_clears_focus_and_prunes_nav_history`. |
| **Keyboard navigation & Help overlay consistency** | `src/app/keybindings.rs`, `src/ui/overlays.rs` (`help_sections`) | **Complete** | `?` Help overlay adapts to `vim_mode`, advertises only active bindings (`]`/`[` included in both modes), and `on_library_key` handles `MainView::AllManga` cleanly. |
| **`Downloads` view check** | `src/ui/sidebar.rs` (`MainView`) | **Confirmed Absent** | `MainView` contains only `ContinueReading`, `AllManga`, and `Details(String)`. No `Downloads` view exists; none was invented. |

---

## 3. Unresolved Defects & Minor Residual Risks

- **Zero P0/P1 unresolved defects.**
- **Minor theoretical TOCTOU window (`step_volume` -> `open_book`, `src/app/reader_controller.rs`):** Between the background preflight probe succeeding and `open_book`'s background open task executing, an archive could theoretically be deleted on disk; `reader_initialized` catches this gracefully with a toast and cleans up without panicking, though the previous reader has already been torn down.
- **Pre-render `cols = 1` default in `ensure_library_nav_rows` (`src/app/views/library.rs`):** Before any `render_all_manga_view` paint has occurred (`cache.cols == 0`), `ensure_library_nav_rows` chunks with `cols = 1` (and `card_w = 0.0` so the next render recomputes true viewport columns). Once rendered, the active `cols` is preserved.

---

## 4. Known Limitations

1. **Dependency-Free `ComicInfo.xml` Subset:** Non-UTF-8 encodings (e.g. UTF-16) and namespace-prefixed child tags (e.g. `<ci:Title>`) are not supported; `read_comic_info` applies to CBZ/ZIP archives and folders (`<= 512 KiB`), returning `None` for CBR/RAR.
2. **Local Vendor Patches (`Cargo.toml` `[patch.crates-io]`):** `gpui-fast-wgpu`, `gpui-component`, and `unrar` are locally patched in `vendor/`; upgrading `gpui-kit` beyond `=0.11.0` requires rebasing `vendor/gpui-fast-wgpu`.
3. **`vendor/gpui-fast-wgpu` Standalone Test Compilation:** `cargo test -p gpui-fast-wgpu` fails to compile `vendor/gpui-fast-wgpu/src/fast/layers/tests.rs:124` (`mod rounded_clip_tests;`) because `../../../../gpui/src/fast/rounded_clip_fixtures.rs` is absent outside the upstream monorepo.

---

## 5. Validation Commands & Exact Results (`devenv shell`)

All workspace validation commands ran after the final Stage 2 Rust edits:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Clean formatting across all workspace targets. |
| `devenv shell cargo check --all-targets --all-features` | `0` | Zero errors, zero warnings. |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Zero Clippy warnings. |
| `devenv shell cargo test --all-targets` | `0` | **524 passed, 0 failed** (`226 passed; 0 failed; 2 ignored` lib + `298 passed; 0 failed; 18 ignored` bin; **20 ignored** benchmarks/opt-in tests; **544 total**). |
| `devenv shell cargo build --release` | `0` | Release binary compiled cleanly (`2m 42s`). |
| `devenv shell cargo test -p gpui-fast-wgpu` | `101` | Pre-existing upstream packaging limitation (`rounded_clip_fixtures.rs` missing). Not claimed as passing. |

---

## 6. Release-Risk Matrix

| Area | Verification Status | Evidence / Notes |
|---|---|---|
| **Core Domain, Persistence, Archive Security, UI Logic** | **Verified (Headless / Unit)** | 524 active tests passing; `#![forbid(unsafe_code)]`; atomic temp-file writes and `verified_on_disk` guards. |
| **Live Wayland Startup, Import & Idle Telemetry** | **Partially Verified** | Verified in Phase G.3 (`./target/release/yomu` on `wayland-0`, `VmRSS = 189.3 MiB` on import, `169.5 MiB` idle, clean `SIGTERM` exit). |
| **Wayland Interactive Input & Visual QA** | **Unverified** | `wtype`, `ydotool`, `xdotool`, and `grim` are not installed in this environment. |
| **Wayland Drag-and-Drop & XDG Portal File Dialogs** | **Unverified** | Requires an interactive user/compositor session. |
| **Fractional HiDPI Scaling** | **Unverified** | Not exercised interactively on a fractional-scale Wayland output. |
| **Intel / AMD GPU Fallback** | **Unverified** | GPU benchmarks ran only on NVIDIA GeForce GTX 1650 (Vulkan). |
| **Actual Driver VRAM Telemetry & Compositor Frame Pacing** | **Unverified** | `reader_vram_budget()` / `estimated_gpu_texture_bytes()` are CPU-side heuristics; `vulkaninfo` and `perf` are unavailable. |
| **Windows & macOS Runtime Compatibility** | **Unverified** | Linux-only test environment; cross-platform `cfg` paths are compile-checked on Linux only. |
| **Vendor Patch Maintenance & Upstream Rebase Risk** | **Inferred Risk** | Upgrading `gpui-kit` beyond `=0.11.0` requires manually rebasing `vendor/gpui-fast-wgpu` and `vendor/gpui-component`. |

---

## 7. Documentation Consistency Findings

- [AGENTS.md](file:///home/sabisho/Projects/yomu/AGENTS.md), [docs/agent-handoff.md](file:///home/sabisho/Projects/yomu/docs/agent-handoff.md), [FINAL_AUDIT_REMEDIATION_STAGE1_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_AUDIT_REMEDIATION_STAGE1_REPORT.md), and [FINAL_AUDIT_REMEDIATION_STAGE2_REPORT.md](file:///home/sabisho/Projects/yomu/FINAL_AUDIT_REMEDIATION_STAGE2_REPORT.md) are consistent with `Cargo.toml` (`tikv-jemallocator = "0.7.0"`, `default = []`, `x11 = ["gpui-kit/x11"]`), `src/ui/cover_cache.rs` (`128` entries / `96 MiB`), `524` active tests (`544` total), and the `gpui-fast-wgpu` test limitation.
- **Minor stale reference outside `AGENTS.md`:** [GEMINI.md](file:///home/sabisho/Projects/yomu/GEMINI.md) Section 4 still mentions `391 active tests` (`407 total`); left untouched during this read-only audit. Historical figures in `docs/agent-handoff.md` (e.g., Phase 10/16 `256`-entry cover cache) remain accurately framed as historical.

---

## 8. Explicit Release Recommendation

Yomu is **Ready with documented limitations** for Linux/Wayland release-candidate distribution, with the documented caveats that interactive Wayland visual/portal/DnD QA, fractional HiDPI, Intel/AMD iGPU fallback, live driver VRAM/scanout telemetry, and native Windows/macOS smoke tests should be executed on target hardware prior to claiming full multi-platform general availability.
