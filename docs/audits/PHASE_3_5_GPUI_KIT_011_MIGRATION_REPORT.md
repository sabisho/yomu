# Phase 3.5 Implementation Report — GPUI Kit 0.11.0 Migration & Dependency Modernization

**Date:** 2026-11-25  
**Scope:** Framework migration from GPUI Kit `0.9.0` (`gpui-fast 0.1.13`) to GPUI Kit `0.11.0` (`gpui-fast 0.1.19`, `gpui-pre 0.3.14`), direct and transitive dependency modernization, Wayland-first Linux configuration with optional `x11` feature, and `vendor/gpui-component` patch reconciliation.

---

## 1. Migration Summary & Dependency Baseline

| Crate / Component | Before (Phase 3) | After (Phase 3.5) | Notes |
| --- | --- | --- | --- |
| `gpui-kit` | `0.9.0` | `0.11.0` (`=0.11.0`) | `default-features = false`, `features = ["component", "assets", "gpui-fast"]` |
| `gpui-fast` | `0.1.13` | `0.1.19` | Preserved via `gpui-fast` feature |
| `gpui-pre` | `0.3.10` | `0.3.14` | Transitive GPUI core |
| `gpui-base` | `0.9.0` | `0.11.0` | Includes `test_support` (`ElementSnapshot`, `find`) |
| `gpui-component` (vendored) | `0.9.0` | `0.11.0` | Upgraded `vendor/gpui-component` with only 2 `Scrollable` methods retained |
| `gpui-kit-assets` | `0.9.0` | `0.11.0` | Official asset bundle |
| `zip` | `2.6.1` | `9.8.2` | `default-features = false, features = ["deflate"]` |
| `dirs` | `6.0.0` | `7.0.0` | Standard XDG/platform directory lookup |
| `toml` | `0.8` | `1.2.3+spec-1.1.0` | Config/theme parsing |
| `fast_image_resize` | `6.x` | `6.2.0` | SIMD image scaling |
| `anyhow` | `1.0` | `1.0.105` | Error context |

---

## 2. Wayland-First Linux Configuration

- **`Cargo.toml` Features:**
  - Added `[features]` with `default = []` and `x11 = ["gpui-kit/x11"]`.
  - Configured `gpui-kit` with `default-features = false` (disabling `gpui-kit`'s default `x11` feature while keeping `component`, `assets`, and `gpui-fast`).
  - Configured `[dev-dependencies]` `gpui-kit` with `default-features = false, features = ["component", "assets", "gpui-fast", "test-support"]`.
- **Feature Tree Verification:**
  - `devenv shell cargo tree -p gpui-kit -e features --depth 1` confirms `gpui-fast-platform` and `gpui-pre-platform` enable `wayland` without `x11`.
  - `devenv shell cargo tree -i x11rb` confirms `x11rb` is absent from the default dependency graph.
  - `devenv shell cargo check --bin yomu --features x11` exits with code 0, preserving optional X11 fallback builds.
  - `ldd target/release/yomu` shows zero direct X11 shared library linkage (`libxcb`, `libX11`, `libXcursor`, `libXi`, `libXrandr` absent); only `libstdc++.so.6`, `libxkbcommon.so.0`, `libgcc_s.so.1`, `libm.so.6`, and `libc.so.6` are dynamically linked.

---

## 3. Vendored `gpui-component` Reconciliation

- Replaced `vendor/gpui-component` with upstream `gpui-component-0.11.0` (removing `Cargo.toml.orig` and `Cargo.lock`).
- Re-applied only the 2 required `Scrollable` methods in `vendor/gpui-component/src/scroll/scrollable.rs` (`track_scroll(&ScrollHandle)` and `scroll_wheel(bool)`), as upstream `0.11.0` still lacks them.
- Dropped the prior `PopupMenu` debug-selector patch: upstream `0.11.0` `PopupMenu` now uses `.id("popup-menu").test_support()` (and `.debug_selector(|| "custom-menu-content".into())` in its own test).
- Updated `vendor/gpui-component/YOMU_PATCHES.md` to document the `0.11.0` patch set.

---

## 4. Breaking API & Test Migrations Resolved

1. **`zip 2 -> 9` (`src/archive.rs`):**
   - `ZipArchive::file_names()` now yields `Result<Cow<'_, str>, ZipError>` instead of `&str`. Updated `list_zip_pages` to filter with `.filter_map(std::result::Result::ok)` and `.map(std::borrow::Cow::into_owned)`.
   - `zip 9.8.2` enforces declared uncompressed sizes internally and rejects spoofed headers with `"File is larger than its declared uncompressed size"`. Updated `streaming_guard_rejects_zip_bomb_with_small_declared_size` in `src/archive.rs` to accept either Yomu's streaming guard message (`"is unreasonably large"`) or `zip 9`'s built-in rejection (`"larger than its declared uncompressed size"`).
2. **`gpui-kit 0.11.0` `PopupMenu` Test Observation (`src/tests.rs`):**
   - In `gpui-kit 0.11.0`, `PopupMenu` registers via `.id("popup-menu").test_support()` (`gpui_base::test_support`) rather than GPUI's `.debug_selector(...)`.
   - Added `popup_menu_bounds(cx: &mut VisualTestContext)` using `gpui_kit::test::TestWindowExt::try_find(window, "popup-menu")` and updated the 10 `popup-menu` assertions in `src/tests.rs`.
3. **Security Audit Cleanup (`.cargo/audit.toml`):**
   - Cleared the 4 obsolete `RUSTSEC-2026-0367..0429` advisory ignores that applied to `zip 2.6.1`. `devenv shell cargo audit` passes with exit code 0 and 0 vulnerabilities across 866 crate dependencies (9 allowed `unmaintained` transitive warnings).
4. **Environment Metadata (`devenv.nix`):**
   - Updated the header comment from `GPUI Kit 0.9.0` to `GPUI Kit 0.11.0`.

---

## 5. Validation & Runtime Smoke Test Results

All checks executed inside `devenv shell`:

- `cargo fmt --all -- --check`: **exit code 0**
- `cargo check --all-targets`: **exit code 0**
- `cargo check --bin yomu --features x11`: **exit code 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit code 0**
- `cargo test --all-targets`: **exit code 0**
  - `src/lib.rs` (`--lib`): **189 passed, 0 failed, 2 ignored**
  - `src/main.rs` (`--bin yomu`): **257 passed, 0 failed, 16 ignored**
  - Total: **446 active tests passing, 0 failed, 18 ignored** (matches Phase 3 baseline)
- `cargo audit`: **exit code 0** (0 vulnerabilities, 866 dependencies scanned)
- `cargo build --release --bin yomu`: **exit code 0**
- **Wayland Startup Smoke Test (`WAYLAND_DISPLAY=wayland-0`):** `devenv shell timeout 2s ./target/release/yomu --no-restore` ran cleanly for 2 seconds until `SIGTERM` (`exit=124`) without crashing or panicking. Interactive visual appearance on a physical Wayland compositor remains **UNVERIFIED**.

---

## 6. Notes for Phase 4 (Native GPUI Kit Component Adoption)

GPUI Kit `0.11.0` (`gpui-component 0.11.0` + `gpui-base 0.11.0`) exposes updated/expanded native APIs relevant for Phase 4:
- **Test & Accessibility Observation:** `gpui_kit::test::TestWindowExt` (`find`, `try_find`, `within`, `ElementSnapshot`) and `.test_support()` across native components (`Button`, `Dialog`, `PopupMenu`, `Sidebar`, `Setting`, `Input`).
- **Native Components Available in `vendor/gpui-component/src/`:** `alert`, `badge`, `breadcrumb`, `button` (`Button`, `ButtonGroup`, `DropdownButton`, `Toggle`), `checkbox`, `dialog` (`Dialog`, `AlertDialog`), `empty`, `form`, `group_box`, `input`, `kbd`, `label`, `list`, `menu` (`ContextMenu`, `DropdownMenu`, `PopupMenu`), `notification`, `popover`, `progress`, `radio`, `resizable`, `scroll`, `searchable_list`, `select`, `separator`, `setting`, `sheet`, `sidebar`, `slider`, `spinner`, `status_bar`, `switch`, `tab`, `tooltip`.
- **Unchanged Platform Gap:** `gpui-fast 0.1.19` still does not synthesize post-lift trackpad inertial `ScrollEvent`s on Linux/Windows, so `PlatformScrollController` remains needed as an isolated non-macOS fallback.
