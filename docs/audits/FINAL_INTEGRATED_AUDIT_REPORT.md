# Yomu — Final Integrated Engineering Audit Report

**Date:** 2026-12-01  
**Scope:** Read-only integrated audit after GPU Optimization Phases A–F and Product UX Phases G.1–G.3.  
**Baseline:** `yomu 26.11.0`, Rust 2024 (`#![forbid(unsafe_code)]`), `gpui-kit = "=0.11.0"`, `gpui-fast 0.1.19`, `gpui-fast-wgpu 0.1.19` (local patch), `wgpu 30.0.1`, `unrar 0.5.8` (local patch), `zip 9`.

---

## 1. Executive Summary

Yomu's core architecture, memory lifecycle, persistence safety, and GPU texture isolation are **structurally sound and production-disciplined** for offline CBZ/CBR/folder reading on Linux/Wayland. Across 520 active unit/UI tests, the three-tier boundary (`src/lib.rs` domain, `src/ui/` presentation, `src/app/` orchestration), `#![forbid(unsafe_code)]`, bounded archive/image decoders, sidecar `progress.json` persistence, and standalone mipmapped GPU page textures work coherently without confirmed crashes or unbounded leaks.

At the same time, this audit identified **one medium-severity parser defect** in `parse_comic_info_xml` (silent field drops on whitespace-padded `<![CDATA[...]]>` and full-parse aborts on any unclosed tag), **several low-severity UX/state edge cases** (keyboard navigation absent in `Downloads`, case-sensitive `series` matching in `step_volume`, eager reader teardown before missing-file check in `step_volume`, and potential `LibraryRowCache` staleness before re-render), **documentation drift** (`AGENTS.md` and `docs/agent-handoff.md` still cite `391` tests and `tikv-jemallocator 0.6.1`), and **unverified runtime surfaces** (live Wayland interactive input/screenshots, driver VRAM counters, fractional HiDPI, iGPU fallback, and Windows/macOS).

---

## 2. Confirmed Strengths

1. **Zero Unsafe Rust & Clean Three-Tier Separation:**
   - `#![forbid(unsafe_code)]` is preserved at the roots of `src/lib.rs` and `src/main.rs`.
   - Core domain logic (`archive`, `imaging`, `library`, `progress`, `layout`, `pagecache`, `vim`, `selection`, `search`) is decoupled from GPUI.
2. **Bounded Memory, Admission Control & Texture Lifecycle:**
   - `DecodeAdmissionController` (`src/pagecache.rs`) bounds concurrent active/prefetch decode reservations against `system_memory_budget()` (`[512 MiB, 3.0 GiB]`).
   - `Reader` enforces dual eviction passes in `sync_reader` (`src/app/reader_controller.rs:1480-1528`) using `reader_vram_budget()` (`[384 MiB, 768 MiB]`) + `estimated_gpu_texture_bytes()` and `system_memory_budget()`.
   - `BoundedCoverCache` (`src/ui/cover_cache.rs`) enforces `128` entries / `96 MiB` and trims to `32` entries / `24 MiB` on `open_book` and `close_book` (`src/app/reader_controller.rs:58-60, 331-333`).
   - `cleanup_current_reader()` + `drain_garbage()` explicitly release textures via `window.drop_image()`.
3. **Resilient Persistence & Archive Security:**
   - `Library` (`library.json` v3) and `ProgressStore` (`progress.json` v1) use atomic temp-file writes, `sync_all()`, `verified_on_disk` overwrite guards, and `backup_corrupt_file`.
   - `is_safe_archive_entry_name` (`src/archive.rs`) blocks path traversal, drive letters/ADS, and null bytes; `read_comic_info` caps extraction at `MAX_COMIC_INFO_BYTES` (`512 KiB`) using `.take(MAX_COMIC_INFO_BYTES + 1)` without disk extraction; `vendor/unrar` enforces `ReadBoundedToVec` against RAR decompression bombs.
4. **Targeted `vendor/gpui-fast-wgpu` Patch:**
   - `WgpuAtlasTextures` (`vendor/gpui-fast-wgpu/src/wgpu_atlas.rs`) isolates large polychrome pages (`max(w, h) >= 1024 || w * h >= 786_432`) into standalone textures, skips redundant `Rgba8` staging copies for BGRA8/R8, generates GPU mipmaps in `before_frame()`, purges `pending_mipmaps` on `remove()` and device loss, and bumps `next_texture_generation` to invalidate `WgpuRenderer` bind-group caches.

---

## 3. Confirmed Defects

| Severity | Location | Finding |
|---|---|---|
| **P1 (Medium)** | `src/library.rs` — `parse_comic_info_xml` (L394, L398–L404) | **Whitespace-padded CDATA dropped & unclosed tags abort entire parse:** `raw_val.strip_prefix("<![CDATA[")` runs before trimming whitespace. Multi-line/indented CDATA (e.g. `<Summary>\n  <![CDATA[...]]>\n</Summary>`) fails `strip_prefix`, hits `else if raw_val.contains('<') { continue; }`, and silently drops the field. Additionally, `body[i..].to_ascii_lowercase().find(&close_needle)?` uses `?` on the function, so any single unclosed tag or whitespace before `>` (`</Notes >`) discards all previously parsed fields and returns `None`. |
| **P2 (Low)** | `src/app/keybindings.rs` — `on_library_key` (L99–L125) | **Library keyboard shortcuts disabled in `Downloads`:** `is_library_view` checks only `MainView::AllManga`, so `Arrows`, `h/j/k/l`, `Home`/`End`, `Enter`, `x`, `Ctrl+A`, and `Ctrl+F`/`/`/`Ctrl+K` do not operate in `MainView::Downloads`. |
| **P2 (Low)** | `src/app/reader_controller.rs` — `step_volume` (L375–L376) | **Case-sensitive `series` comparison:** `step_volume` compares `b.series.as_deref().map(str::trim) == Some(s)` case-sensitively, whereas `Library::add` (`src/library.rs:1735`) normalizes series case-insensitively. Manually edited or legacy mixed-case `series` values will not step across volumes. |
| **P2 (Low)** | `src/app/reader_controller.rs` — `step_volume` & `open_book` (L57, L415–L416) | **Eager reader teardown before target volume existence check:** `step_volume` calls `open_book(&target_id, ...)`, which calls `cleanup_current_reader()` before `reader_initialized` discovers a missing file on disk. If the next/previous volume is missing, the user is ejected from the current book back to the library instead of remaining on the current volume. |
| **P2 (Low)** | `src/app/views/library.rs` — `library_nav_items` (L721–L765) | **Potential stale `LibraryRowCache` read before re-render:** `library_nav_items()` reads `self.library_row_cache.borrow()` directly. If a keyboard navigation action runs after `enter_group_named`, `exit_group`, or a filter/sort mutation before `render_all_manga_view` refreshes the cache, it reads the previous view's rows. |
| **P3 (Trivial)** | `src/app/actions.rs` — `remove_books_domain` (L757–L787) | **Stale `focused_library_item` / `nav_history` not eagerly cleared on removal:** Safe at runtime (lookup misses fall back cleanly and `Details` renders `Empty` fallback), but leaves stale IDs until the next user action. |

---

## 4. Potential Risks Requiring Manual Verification

1. **Vendor Patch Maintenance (`Cargo.toml` `[patch.crates-io]`):** Local patches for `gpui-fast-wgpu`, `gpui-component`, and `unrar` require manual rebasing if `gpui-kit` is upgraded beyond `=0.11.0`.
2. **Large-Texture Staging Copy (`6144×6144`):** `queue.write_texture` still performs a UI-thread CPU staging copy (`~33 ms` measured at `6144²` in `phase_d_gpu_bench`, though normal `Tier 2048` pages are `~3 ms`).
3. **Interactive Wayland, HiDPI & Cross-Platform Behavior:**
   - Interactive Wayland pointer/keyboard injection (`wtype`/`ydotool` unavailable), compositor screenshots (`grim` unavailable), Wayland drag-and-drop, and XDG portal file dialogs.
   - Fractional HiDPI scaling and non-NVIDIA GPU fallback (Intel/AMD Vulkan).
   - Physical Windows and macOS builds and runtime behavior.

---

## 5. Documentation Inconsistencies

1. **`AGENTS.md` (L36) & `docs/agent-handoff.md` (L305):** Still report `391 active tests` (`171` lib + `220` bin + `16` benchmarks = `407` total), whereas `docs/agent-handoff.md` Section 1 (L14) and `PRODUCT_PHASE_G3_REPORT.md` report **520 active tests** (`225` lib + `295` bin + `20` ignored = `540` total).
2. **`AGENTS.md` (L147):** States `tikv-jemallocator = "0.6.1"`, whereas `Cargo.toml` (L48) and `docs/agent-handoff.md` (L159) use `tikv-jemallocator = "0.7.0"`.
3. **`AGENTS.md` (L20) vs `docs/agent-handoff.md` (L11):** `AGENTS.md` describes `Wayland-native with X11 fallback`, whereas `Cargo.toml` (`default = []`, `x11 = ["gpui-kit/x11"]`) and `docs/agent-handoff.md` reflect Wayland-only by default with opt-in `--features x11`.
4. **`docs/agent-handoff.md` (L92, L143):** Historical Phase 10/16 summaries cite a `256-entry` cover cache (`~138 MB`), while the current `BoundedCoverCache` (`src/ui/cover_cache.rs:16-19`) caps at `128` entries / `96 MiB`.

---

## 6. Missing Tests

1. **`ComicInfo.xml` Real-World Edge Cases:**
   - Multi-line / whitespace-padded `<![CDATA[...]]>` inside `<Summary>` or `<Title>`.
   - Unclosed or malformed sibling/unknown tags inside `<ComicInfo>`.
   - XML comments inside text elements, UTF-16 BOM / non-UTF-8 graceful rejection, and prefixed child tags.
   - Folder-level `ComicInfo.xml` import (`SourceKind::Folder`) and CBR/RAR graceful `None`.
2. **Volume Stepping Edge Cases:** `step_volume` when the target adjacent volume is missing from disk, and mixed-case `series` matching.
3. **Downloads View Keyboard Navigation:** Keyboard focus, `Enter`, `x`, and `Ctrl+A` in `MainView::Downloads`.
4. **Vendor Crate Test Execution:** `cargo test --all-targets` in the root workspace does not execute `vendor/gpui-fast-wgpu` unit tests unless invoked with `-p gpui-fast-wgpu`.

---

## 7. Prioritized Recommendations

- **P0 (Correctness / Security Blockers):** *None confirmed.* Archive path traversal, decompression-bomb bounds, `#![forbid(unsafe_code)]`, and persistence overwrite guards are intact.
- **P1 (Important Reliability Issues):**
  1. Fix `parse_comic_info_xml` (`src/library.rs`) to trim `raw_val` before checking `<![CDATA[`, and recover/skip rather than aborting the entire parse when an inner/unknown tag lacks a matching close tag.
- **P2 (Worthwhile Improvements):**
  2. Support keyboard navigation/selection/search in `MainView::Downloads` (`src/app/keybindings.rs`).
  3. Use `eq_ignore_ascii_case` for `series` comparison in `step_volume` (`src/app/reader_controller.rs`), and check target file existence before tearing down the active reader.
  4. Ensure `library_nav_items` refreshes or invalidates stale `LibraryRowCache` when `open_group`/query/sort changed prior to render.
  5. Reconcile outdated test counts (`391` -> `520`) and `tikv-jemallocator` version (`0.6.1` -> `0.7.0`) in `AGENTS.md` and `docs/agent-handoff.md`.
- **P3 (Optional Polish):**
  6. Clear `focused_library_item` on book removal in `remove_books_domain`.
  7. Add `cargo test -p gpui-fast-wgpu` to the documented validation commands.

---

## 8. Areas Where Evidence Is Insufficient

- **Actual Driver VRAM Usage & Compositor Frame Pacing:** `reader_vram_budget()` and `estimated_gpu_texture_bytes()` are CPU-side heuristic estimates. `vulkaninfo`, `perf`, and live driver VRAM counters were unavailable in this environment; `phase_d_gpu_bench` measured `wgpu` submission and `device.poll(Wait)` timings rather than Wayland compositor scanout jitter.
- **Interactive Wayland Visuals & Input:** `wtype`, `ydotool`, `xdotool`, and `grim` are absent, so focus rings, `?` Help overlay alignment, `Details` layout, and drag-and-drop/XDG portals remain unverified on a live compositor.
- **Multi-GPU & Non-Linux Platforms:** Intel/AMD iGPU Vulkan fallback, fractional scaling, Windows, and macOS runtimes were not executed in this Linux-only environment.
