# Phase 3: Reader & Application Performance — Implementation Report

**Status:** Completed  
**Scope:** Image decoding/probing overhead, reader rendering/Vim hot-path allocations, UI responsiveness/redundant refreshes, and persistence scheduling.

---

## 1. Performance Issues Investigated & Root Causes

### Batch 1 — Image Decoding, Dimension Probing & Conversion Overhead
1. **Opaque non-JPEG decode + resize allocated an extra full-image buffer (`src/imaging.rs`)**
   - *Root Cause:* `decode_fit_bgra` converted opaque PNG/WebP/GIF images to `RgbImage`, optionally resized with `resize_rgb`, and then allocated a second full `RgbaImage` in `rgb_to_bgra`.
   - *Fix:* Unified opaque and alpha paths in `decode_fit_bgra` to use `img.into_rgba8()`, `resize_rgba(..., alpha)`, and in-place R/B channel swap via `as_chunks_mut::<4>()`, removing `rgb_to_bgra` and eliminating the extra full-image buffer allocation.
2. **Duplicate JPEG decode on corrupt JPEGs (`src/imaging.rs`)**
   - *Root Cause:* When `decode_jpeg_fit_bgra` failed on a corrupt `0xFF 0xD8`-prefixed image, `decode_fit_bgra` fell through to `image::ImageReader` (`decode`), invoking `zune-jpeg` a second time.
   - *Fix:* Returned `decode_jpeg_fit_bgra(bytes, max_w, max_h)` directly for `0xFF 0xD8` inputs.
3. **RAR dimension probing decompressed entire images up to 256 MiB (`vendor/unrar/src/open_archive.rs`, `src/archive.rs`)**
   - *Root Cause:* `probe_page_dimensions` for `ArchiveFormat::Rar` called `read_rar_page`, decompressing the full image into memory just to parse its header.
   - *Fix:* Added `OpenArchive::read_prefix(max_bytes)` (`PrefixBuffer` + `ReadPrefixToVec`) in `vendor/unrar/src/open_archive.rs`, which collects at most 64 KiB and aborts native UnRAR decompression early. Wired `read_prefix(64 * 1024)` into `probe_page_dimensions` and single-target `probe_pages_dimensions` (with `is_safe_archive_entry_name` validation).

### Batch 2 — Reader Rendering & Vim Paths
4. **Per-frame `format!` allocations in `reader_header` (`src/ui/reader.rs`)**
   - *Fix:* Replaced `format!("Page layout: {}", ...)` and `format!("Fit mode: {}", ...)` with static `&'static str` matches.
5. **Unconditional `cx.notify()` on no-op Vim keystrokes (`src/app/keybindings.rs`)**
   - *Fix:* Checked `actions.is_empty()` and `reader.vim.status() == prev_status` before calling `cx.notify()` in Vim mode.

### Batch 3 — UI Responsiveness & Frequent Allocations
6. **Redundant `window.refresh()` in Settings callbacks (`src/app/views/settings.rs`)**
   - *Fix:* Removed 16 redundant `window.refresh()` calls that followed `yomu.update(cx, ...)` (which already invokes `cx.notify()`).
7. **Full-library scan in `prune_open_group` (`src/main.rs`)**
   - *Fix:* Replaced `directory_groups(self.library.books()).iter().any(...)` with a zero-allocation `self.library.books().iter().any(|b| book_belongs_to_group(b, open_key))`.
8. **Per-item clones & `format!` in `build_group_context_menu` and `render_continue_reading_view` (`src/app/actions.rs`, `src/ui/continue_reading.rs`)**
   - *Fix:* Shared `Arc<[String]>` and `Arc<str>` across group menu items instead of cloning `Vec<String>` and formatting `"group:{group_key}"` per item; replaced `format!("queue-item-{}", item.book.id)` with `ElementId::from(("queue-item", yomu::util::fnv1a(item.book.id.as_bytes())))`.

### Batch 4 — Persistence Scheduling
9. **Multiple overlapping debounce timers on rapid page turns (`src/app/persistence.rs`)**
   - *Root Cause:* `save_progress_debounced` and `save_library_debounced` spawned a new detached 500 ms timer task on every page turn or mutation even when a timer was already pending.
   - *Fix:* Converted both to single-flight debounce loops gated by `progress_save_pending` / `save_pending`, spawning at most one active timer task per pending window while preserving `AUTOSAVE_DEBOUNCE` and `AUTOSAVE_MAX_DELAY`.

---

## 2. Files Modified
- [src/imaging.rs](file:///home/sabisho/Projects/yomu/src/imaging.rs)
- [vendor/unrar/src/open_archive.rs](file:///home/sabisho/Projects/yomu/vendor/unrar/src/open_archive.rs)
- [src/archive.rs](file:///home/sabisho/Projects/yomu/src/archive.rs)
- [src/ui/reader.rs](file:///home/sabisho/Projects/yomu/src/ui/reader.rs)
- [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs)
- [src/app/views/settings.rs](file:///home/sabisho/Projects/yomu/src/app/views/settings.rs)
- [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs)
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs)
- [src/ui/continue_reading.rs](file:///home/sabisho/Projects/yomu/src/ui/continue_reading.rs)
- [src/app/persistence.rs](file:///home/sabisho/Projects/yomu/src/app/persistence.rs)

---

## 3. Targeted Tests & Checks
- `devenv shell cargo fmt --all -- --check` — verified
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — verified
- `devenv shell cargo test --lib -- imaging::tests archive::tests` — verified (`probe_page_dimensions_cbr_uses_prefix_and_reads_valid_dims` added)

---

## 4. Expected Impact & Items Requiring Benchmarking
- **Code-level optimizations (expected impact, unbenchmarked in this phase):**
  - Eliminating full-page decompression during single-page RAR dimension probing (from up to 256 MiB to 64 KiB).
  - Eliminating one full-frame `RgbaImage` allocation per opaque non-JPEG decode.
  - Eliminating 16 redundant `window.refresh()` redraws on Settings changes, per-event debounce task spawns during rapid page turns, and per-frame/per-menu-item string allocations.
- **Requires benchmarking in final verification phase:** Cold/warm CBR probe latency on large archives, PNG/WebP decode throughput, and rapid page-turn executor task counts.

---

## 5. Deferred Issues (Out of Scope for Phase 3)
- `import_paths` 16 ms `std::sync::mpsc` polling loop (`src/app/import.rs`) and `reload_custom_themes` / `watch_custom_theme_file` (`src/app/theme_controller.rs`, `src/app/state.rs`): deferred to avoid introducing new async-channel dependencies or altering theme-watcher lifecycle before Phase 4/5.
- `show_info` pill `format!` (`src/ui/reader.rs:908-929`) and `ContinueReadingViewCache` `PathBuf`/`String` clones (`src/app/views/continue_reading.rs`): minor allocations left untouched until Phase 5 UI modernization.
