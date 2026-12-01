# Yomu — Audit Remediation Wave 5 Report (`AUDIT-017`–`AUDIT-022`)

**Date:** 2026-12-01  
**Base HEAD:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (`Tidied up the repo`)  
**Roadmap Structure Note:** The comprehensive audit defined a **5-wave** dependency-aware plan in [REMEDIATION_ROADMAP.md](REMEDIATION_ROADMAP.md) (and [MASTER_AUDIT_REPORT.md](MASTER_AUDIT_REPORT.md)), not a 7-wave plan. Wave 5 is the final original wave.  
**Independent Review:** **APPROVED** (`AUDIT-017`–`AUDIT-022`).

---

## 1. Wave 4 Regression Review

- **GPU Capability Handling (`AUDIT-014`):** Verified every `WgpuAtlas` creation path. Production callers (`WgpuAtlas::from_context` and `WgpuAtlas::handle_device_lost`) pass `context.color_atlas_supports_render_attachment`, derived from `adapter.get_texture_format_features(color_texture_format).allowed_usages.contains(RENDER_ATTACHMENT)` on both native and web backends. `WgpuAtlas::new(..., true)` is used only in tests. `MipmapGenerator::new` returns `None` when `!supports_render_attachment`, and `push_texture` omits `RENDER_ATTACHMENT` and sets `mip_level_count = 1`. No regressions found.
- **Asynchronous Cover Deletion (`AUDIT-016`):** Verified `remove_covers_background` (`src/app/actions.rs`) and its callers (`remove_book`, `remove_books`). `DataDirs::remove_book_covers` validates safe book IDs (traversal-protected) and unlinks cached covers off the UI thread via `cx.background_executor()`. Theoretical overlap between `remove_covers_background` and immediate re-import of the exact same path connects to deferred `AUDIT-026` (`covers_dir` background mutex); no active regression or duplicate logic found.

---

## 2. Wave 5 Findings & Classifications

| Finding | Classification | Summary |
|---|---|---|
| `AUDIT-017` | **CONFIRMED & DEFERRED** | `devenv shell cargo test -p gpui-fast-wgpu --no-run` still exits `101` due to missing upstream `vendor/gpui-fast-wgpu/src/fast/layers/../../../../gpui/src/fast/rounded_clip_fixtures.rs`. Unrelated vendored files intentionally left unmodified. |
| `AUDIT-018` | **FIXED** | Removed `#[cfg_attr(test, allow(dead_code))]` from `reload_custom_themes` (`src/app/theme_controller.rs`) and `load_custom_themes` (`src/ui/theme.rs`); added 3 deterministic `#[gpui_kit::test]` tests covering live `themes.toml` color updates, malformed TOML preservation, and active custom theme removal fallback. |
| `AUDIT-019` | **FIXED** | Added 3 deterministic `#[gpui_kit::test]` tests in `src/ui/cover_cache.rs` (`test_cover_cache_load_tracks_decoded_bytes`, `test_cover_cache_byte_budget_eviction`, `test_cover_cache_trim_for_reader_preserves_lru_order`) exercising `BoundedCoverCache::load`, byte-budget eviction, and `trim_for_reader` with real 32×32 RGBA PNGs and RAII temp cleanup. |
| `AUDIT-020` | **FIXED (Incremental)** | Moved `render_reader` to [reader.rs](file:///home/sabisho/Projects/yomu/src/app/views/reader.rs) (registered in `src/app/views/mod.rs`) and moved the remaining `impl Yomu` block out of [main.rs](file:///home/sabisho/Projects/yomu/src/main.rs) into [state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs), reducing `src/main.rs` from ~1,340 to ~541 lines with zero `impl Yomu` blocks remaining in `main.rs`. (Broad `Yomu` field grouping avoided where it would cause high churn across `src/tests.rs`.) |
| `AUDIT-021` | **FIXED** | Moved `LibraryGroup`, `GroupKey`, `directory_groups`, `book_belongs_to_group`, and `sort_groups` to Tier 1 ([library.rs](file:///home/sabisho/Projects/yomu/src/library.rs)); added `book_matches_book_group` and reused it in `Yomu::step_volume` (`src/app/reader_controller.rs`) to eliminate series case-folding drift; updated all Tier 3 callers (`src/main.rs`, `src/app/actions.rs`, `src/app/views/continue_reading.rs`, `src/app/views/library.rs`, `src/tests.rs`); added unit test `book_matches_book_group_matches_unicode_case_and_directory_fallback`. |
| `AUDIT-022` | **FIXED** | Relocated `src/ui/reader_state.rs` to [reader_state.rs](file:///home/sabisho/Projects/yomu/src/app/reader_state.rs), updated `src/app/mod.rs`, `src/ui/mod.rs`, `src/ui/reader.rs`, `src/app/reader_controller.rs`, and `src/tests.rs`. |

---

## 3. Validation Matrix

| Check | Command | Exit Code | Result |
|---|---|---:|---|
| Format check | `devenv shell cargo fmt --all -- --check` | `0` | Pass |
| Type check | `devenv shell cargo check --all-targets` | `0` | Pass |
| Clippy strict | `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Pass |
| Core unit tests (`--lib`) | `devenv shell cargo test --all-targets` | `0` | **230 passed**, 0 failed, 2 ignored (`7.70s`) |
| Binary UI tests (`--bin yomu`) | `devenv shell cargo test --all-targets` | `0` | **325 passed**, 0 failed, 18 ignored (`18.57s`) |
| Total active tests | — | `0` | **555 passed**, 0 failed, 20 ignored (`575` total) |
| Release build | `devenv shell cargo build --release` | `0` | Pass (`Finished release profile [optimized] target(s) in 2m 24s`) |
| Vendor GPU crate tests | `devenv shell cargo test -p gpui-fast-wgpu --no-run` | `101` | Pre-existing missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |

---

## 4. Remaining Open Findings (Deferred)

- **Critical:** `0`
- **High:** `1` (`AUDIT-017` — upstream `vendor/gpui-fast-wgpu` missing `rounded_clip_fixtures.rs`)
- **Medium (`37`):** `AUDIT-023`–`AUDIT-059` (deferred across Waves 2–5)
- **Low (`25`):** `AUDIT-060`–`AUDIT-084` (deferred across Waves 2–5)
