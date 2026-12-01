# Yomu — Platform, Reliability & Workflow Audit (Phase G)

**Date:** 2026-12-01  
**Audited Files:** [`src/library.rs`](file:///home/sabisho/Projects/yomu/src/library.rs), [`src/progress.rs`](file:///home/sabisho/Projects/yomu/src/progress.rs), [`src/archive.rs`](file:///home/sabisho/Projects/yomu/src/archive.rs), [`src/app/import.rs`](file:///home/sabisho/Projects/yomu/src/app/import.rs), [`src/app/persistence.rs`](file:///home/sabisho/Projects/yomu/src/app/persistence.rs), [`src/app/actions.rs`](file:///home/sabisho/Projects/yomu/src/app/actions.rs), [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)

---

## 1. Workflow & Data-Safety Verification (Source + Test Verified)

| Workflow | Current Behavior & Safeguards | Status |
|---|---|---|
| **Importing Files & Folders** | Non-blocking XDG portal `prompt_for_paths`, bounded `<= 4`-worker background import (`import_paths_with_progress_cancellable`), cooperative cancel, stale temp cleanup. | **Already acceptable** |
| **Duplicate Imports** | Canonical path deduplication; `ImportReport::summary()` reports `"Imported N · M already in library"` via toast. | **Already acceptable** |
| **Archive Errors & Bombs** | `is_safe_archive_entry_name` rejects `../`, drive letters, ADS, null bytes; `MAX_PAGE_BYTES` (`256 MiB`) & `MAX_PIXELS` guard CBZ/CBR/folder reads; encrypted/corrupt archives surface error UI cleanly. | **Already acceptable** |
| **Corrupted Images** | Failed decodes mark `reader.failed` (never polluted by cancelled prefetch tasks) and render `reader_page_error` without crashing. | **Already acceptable** |
| **Removing Books & Folders** | Only removes library entries & generated cover cache; **never** deletes user comic files on disk; confirms bulk/destructive actions via `AlertDialog`. | **Already acceptable** |
| **Restart & Progress Persistence** | `library.json` (v3) + `progress.json` (v1) use temp+fsync+atomic-rename, `UnsupportedVersion` pre-checks, `.corrupt` collision-safe backups, and graceful shutdown flush (`request_quit`). | **Already acceptable** |
| **Missing Files on Disk** | `open_book` checks existence asynchronously off UI thread, closes loading reader cleanly, updates `missing_book_ids`, and shows `"“Title” is missing from disk"` toast. | **Already acceptable** |

---

## 2. Platform & Runtime Verification Matrix (Linux/Wayland Focus)

| Platform / Feature | Verification Level | Notes |
|---|---|---|
| **Linux Wayland (`wayland-0`) Startup, CBZ CLI Import & Clean Exit** | **Runtime-verified** | `./target/release/yomu` launched cleanly (`169.5 MiB` idle RSS, `205.0 MiB` settled CBZ import RSS, `0` errors). |
| **NVIDIA GTX 1650 Vulkan Texture & Mipmap Pipeline** | **Runtime-verified** | `phase_d_gpu_bench` verified `2048²`–`8192²` textures and real GPU `Lanczos3`-validated mipmapping. |
| **XDG Desktop Entry & Icons (`--install-desktop`)** | **Runtime-verified** | Validated in prior release-readiness pass (`desktop-file-validate`). |
| **Keyboard Focus Restoration Across Dialogs** | **Headless-verified** | `test_closing_series_dialog_restores_root_focus` + 513 active tests passing. |
| **Wayland DnD, Portal File Dialogs, Fractional HiDPI, Intel iGPU Fallback** | **Unverified at runtime** | Source-level abstractions exist (`scale_factor()`, `prompt_for_paths`, fallback to `mip=1`), but live GUI interaction was not driven (`wtype`/`ydotool`/`grim` unavailable). |
| **Windows & macOS** | **Unverified** | Source-level `cfg` gates only; no runtime testing performed. |
