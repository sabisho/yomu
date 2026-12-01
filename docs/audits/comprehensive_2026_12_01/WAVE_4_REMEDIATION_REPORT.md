# Yomu — Audit Remediation Wave 4 Report (`AUDIT-014` & `AUDIT-016`)

**Date:** 2026-12-01  
**Base HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Working Tree:** Uncommitted changes from Waves 1–4 preserved cleanly (`git status -sb` shows no commits/resets).  
**Independent Review:** **APPROVED** (`AUDIT-014` and `AUDIT-016`).

---

## 1. Summary of Implemented Fixes

### `AUDIT-014` (HIGH) — GPU `RENDER_ATTACHMENT` Format Selection & `MipmapGenerator` Gating
- **Root Cause:** `WgpuContext::select_color_texture_format` checked only `TEXTURE_BINDING | COPY_DST`, and `MipmapGenerator::new` checked only format name (`Bgra8Unorm` / `Rgba8Unorm`) instead of whether `RENDER_ATTACHMENT` is supported by the adapter for that format. On OpenGL/GLES fallback where `Bgra8Unorm` lacks `RENDER_ATTACHMENT`, standalone page textures in `WgpuAtlasTextures::push_texture` requested `RENDER_ATTACHMENT` and generated mipmaps via render passes, triggering wgpu validation errors.
- **Files Modified:**
  - [wgpu_context.rs](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_context.rs):
    - Added `pub(crate) color_atlas_supports_render_attachment: bool` to `WgpuContext` and populated it from `adapter.get_texture_format_features(color_texture_format).allowed_usages.contains(RENDER_ATTACHMENT)` in both `from_native_adapter_and_device` and `new_web_with_backend`.
    - Updated `select_color_texture_format` to prefer `Bgra8Unorm` with `TEXTURE_BINDING | COPY_DST | RENDER_ATTACHMENT`, fall back to `Rgba8Unorm` with `RENDER_ATTACHMENT` (with a warning), and only fall back to `TEXTURE_BINDING | COPY_DST` without `RENDER_ATTACHMENT` if neither format supports it.
  - [wgpu_atlas.rs](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/src/wgpu_atlas.rs):
    - Added `WgpuAtlas::new_with_mipmap_support(..., supports_render_attachment)` (`WgpuAtlas::new` delegates with `true`).
    - Wired `context.color_atlas_supports_render_attachment` in `WgpuAtlas::from_context` and `WgpuAtlas::handle_device_lost`.
    - Gated `MipmapGenerator::new(device, format, supports_render_attachment)` to return `None` when `!supports_render_attachment`, causing `push_texture` to omit `RENDER_ATTACHMENT` and use `mip_level_count = 1`.
    - Added 2 unit tests: `mipmap_generator_disabled_without_render_attachment` and `standalone_without_render_attachment_disables_mipmaps_and_render_attachment_usage`.

### `AUDIT-016` (HIGH) — $O(N)$ Batch Book Removal & Async Cover Cleanup
- **Root Cause:** Deleting $M$ books in `Yomu::remove_books_domain` looped calling `Library::remove` (shifting `Vec<Book>` and rebuilding `index_by_id` in $O(M \cdot N)$), `ProgressStore::remove` per ID, and `DataDirs::remove_book_covers` (4 synchronous `unlink` syscalls per book on the UI thread).
- **Files Modified:**
  - [library.rs](file:///home/sabisho/Projects/yomu/src/library.rs):
    - Made `DataDirs::remove_book_covers` `pub`.
    - Added `Library::remove_batch(&mut self, ids: &[String]) -> usize` with an empty/single-ID fast path, `HashSet` + `Vec::retain` + single $O(N)$ `rebuild_index()`, `favorites` cleanup, `bump_mutation_seq()` only when at least one book is removed, and zero filesystem I/O.
    - Added unit test `library::tests::remove_batch_single_multi_favorites_and_large_batch` (verifying single, multi, favorites, and 1,000-of-2,000 batch removal).
  - [actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs):
    - Updated `Yomu::remove_books_domain` to call `self.library.remove_batch(ids)` and `self.progress.remove_batch(ids.iter().map(String::as_str))` with zero UI-thread `unlink` syscalls, and to reset `MainView::Details(detail_id)` to `MainView::AllManga` whenever `ids` contains `detail_id`.
    - Added `Yomu::remove_covers_background` offloading `DataDirs::remove_book_covers` onto `cx.background_executor()`, called from both `remove_book` and `remove_books`.
    - Added UI tests `app::actions::tests::test_audit_016_remove_books_cleans_state_persists_and_deletes_covers_async` and `app::actions::tests::test_audit_016_large_batch_removal_consistency`.

---

## 2. Validation Matrix

| Check | Command | Exit Code | Result |
|---|---|---:|---|
| Format check | `devenv shell cargo fmt --all -- --check` | `0` | Pass |
| Type check | `devenv shell cargo check --all-targets` | `0` | Pass |
| Clippy strict | `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Pass |
| Core unit tests (`--lib`) | `devenv shell cargo test --all-targets` | `0` | **229 passed**, 0 failed, 2 ignored (`8.23s`) |
| Binary UI tests (`--bin yomu`) | `devenv shell cargo test --all-targets` | `0` | **319 passed**, 0 failed, 18 ignored (`20.83s`) |
| Total active tests | — | `0` | **548 passed**, 0 failed, 20 ignored (`568` total) |
| Release build | `devenv shell cargo build --release` | `0` | Pass (`Finished release profile [optimized] target(s) in 2m 47s`) |
| Vendor GPU crate tests | `devenv shell cargo test -p gpui-fast-wgpu --no-run` | `101` | Pre-existing compile failure: missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` in `vendor/gpui-fast-wgpu/src/fast/layers/tests.rs:124` |

**Unverified Runtime Scope:** OpenGL/GLES adapter fallback and live Wayland rendering were not executed interactively in this step (**UNVERIFIED** on live Wayland/GLES hardware).

---

## 3. Remaining Open High Findings (After Wave 4)

6 High findings remain open (deferred to Wave 5):
- `AUDIT-017` — `gpui-fast-wgpu` unit & GPU texture lifecycle tests fail to compile
- `AUDIT-018` — `reload_custom_themes` has zero test coverage
- `AUDIT-019` — `BoundedCoverCache::load`, byte-budget eviction, and `trim_for_reader` untested
- `AUDIT-020` — Monolithic `Yomu` god object
- `AUDIT-021` — Inverted tier dependency: grouping/sorting in `src/ui/library_view.rs`
- `AUDIT-022` — `Reader` session state mislocated in Tier 2 (`src/ui/reader_state.rs`)
