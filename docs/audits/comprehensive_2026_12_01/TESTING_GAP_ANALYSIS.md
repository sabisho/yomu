# Yomu — Testing Gap Analysis

**Baseline:** 524 active tests passing (226 lib + 298 bin) + 20 ignored benchmarks = 544 total. `cargo test -p gpui-fast-wgpu` fails to compile (exit 101).

---

## 1. High-Priority Testing Gaps

| ID | Severity | Subsystem | Gap Description | Recommended Test Scenario |
|---|---|---|---|---|
| `AUDIT-017` | **HIGH** | `vendor/gpui-fast-wgpu` | `cargo test -p gpui-fast-wgpu` fails to compile (`rounded_clip_fixtures.rs` missing), so standalone page texture freeing, pending mipmap cancellation, and device-loss recovery tests never run | Decouple/stub missing fixture in a test target so `wgpu_atlas` and `dynamic_textures` tests execute in CI |
| `AUDIT-018` | **HIGH** | Theme Hot-Reload (`theme_controller.rs`, `theme.rs`) | `reload_custom_themes` and `load_custom_themes` have zero test coverage (`#[cfg_attr(test, allow(dead_code))]`) | `#[gpui_kit::test]` mutating `themes.toml` (update colors, malformed TOML, delete active theme) and asserting `UiColors` & fallback |
| `AUDIT-019` | **HIGH** | `BoundedCoverCache` (`src/ui/cover_cache.rs`) | Existing test only calls `insert_item` with `bytes: 0`; `load()`, 96 MiB byte-budget eviction, and `trim_for_reader()` are untested | `#[gpui_kit::test]` exercising `load()`, byte-budget eviction, and `trim_for_reader()` |

---

## 2. Medium-Priority Testing Gaps & Suite Hygiene

| ID | Severity | Subsystem | Gap Description | Recommended Test Scenario |
|---|---|---|---|---|
| `AUDIT-057` | **MEDIUM** | Desktop Icon (`src/app/desktop.rs:304-334`) | `test_app_logo_image_bgra_channel_order_and_no_blue_tint` swaps a local `raw_pixel` copy without inspecting `app_logo_image()` pixels | Inspect actual `RenderImage` frame buffer / dimensions |
| `AUDIT-058` | **MEDIUM** | Test Isolation & Flakiness | `test_custom_theme_metadata_and_atomic_replacement` uses `sleep(20ms)` for mtime; ~22 tests in `archive.rs` use 1s-resolution `now_secs()` or static temp dir names; `archive.rs:2188` (`chmod 0o000`) assumes non-root | Use PID + `AtomicU64` unique temp dirs (like `src/tests.rs:46`) |
| `AUDIT-059a` | **MEDIUM** | `ComicInfo.xml` (`archive.rs`, `library.rs`) | `SourceKind::Folder` `read_comic_info` (symlink escape, >512 KiB), ZIP nested vs root precedence, UTF-8 BOM, XML comments (`<!-- <Title> -->`), self-closing tags, and entity decoding untested | Unit tests + property/fuzz corpus for `parse_comic_info_xml` and `read_comic_info` |
| `AUDIT-059b` | **MEDIUM** | Spreads & Volume Stepping | `ForceSingle` on wide landscape spread in Double mode untested; directory-fallback `step_volume`, natural `Vol 2`/`Vol 10` order, corrupt target, and mid-probe close untested | `#[gpui_kit::test]` for `ForceSingle` splitting and `step_volume` edge cases |
| `AUDIT-059c` | **MEDIUM** | Cache Clear, Keybindings & Continuous Scroll | `clear_thumbnail_cache` execution, `Overlay::Settings` `j`/`k`/`1`–`6`, `Overlay::Confirm` `y`/`n`/`q`, Vim `hjkl` in Library, `page_decoded` continuous scroll-offset compensation, and corrupt-page spread error UI untested | `#[gpui_kit::test]` suite covering modal keys, `clear_thumbnail_cache`, and continuous scroll compensation |

---

## 3. Recommended Regression Tests for New Audit Findings
- `AUDIT-001`: Assert steady-state Library view schedules no repeating animation frames.
- `AUDIT-002`: Assert `sync_reader` does not re-queue budget-evicted prefetch pages when `keep` exceeds `reader_vram_budget()`.
- `AUDIT-003`: Open continuous `Reader` at `page = 10` with `orig_sizes = vec![None; 20]` and assert `sync_reader` dispatches page `10`.
- `AUDIT-004`: Start `import_paths`, call `clear_all_data` mid-import, assert `library.books().is_empty()`.
- `AUDIT-006`: Startup with `UnsupportedVersion` `library.json` + non-empty `progress.json`, save settings, assert `progress.json` retains all entries.
- `AUDIT-007`: Click `properties-close`, `help-close`, `series-cancel` and assert `overlay.is_none()`.
- `AUDIT-011` / `AUDIT-012`: `vendor/unrar` null `p1` callback test and `\0` path `Err` test.
- `AUDIT-015`: Assert `mutation_seq` unchanged on already-probed `page_decoded` and new dimensions persisted on `request_quit`.
