# Phase 6 — Platform Integration & Real-World Runtime Audit Report

**Date:** 2026-11-29  
**Host Environment:** NixOS Linux (`WAYLAND_DISPLAY=wayland-0`, `DISPLAY=:0`, `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=umbriel`)  
**GPUI Kit Version:** `gpui-kit = 0.11.0` (with `gpui-fast` feature)  
**Test Baseline:** 484 active tests passing (209 lib + 275 bin; 18 ignored).

---

## 1. Runtime & Desktop Integration Testing Procedures Executed

1. **CLI & Help/Version Verification:**
   - Executed `devenv shell ./target/debug/yomu --version` (`yomu 26.11.0`) and `devenv shell -- ./target/debug/yomu --help`.
2. **XDG Desktop & Icon Installation/Uninstallation:**
   - Executed `XDG_DATA_HOME="$TMP_XDG" devenv shell ./target/debug/yomu --install-desktop` and `--uninstall-desktop`.
   - Verified creation of `applications/yomu.desktop`, `pixmaps/yomu.png`, all 8 hicolor icon sizes (`16x16`..`512x512`), `gtk-update-icon-cache` execution, and clean removal on `--uninstall-desktop`.
3. **Nix Flake `.desktop` Validation:**
   - Executed `nix build .#checks.x86_64-linux.desktop-file --no-link` (`desktop-file-validate packaging/yomu.desktop`), exited `0`.
4. **Live Wayland Launch Outside Repository (`/tmp`) + Unicode/Space Path Import:**
   - Launched `/home/sabisho/Projects/yomu/target/debug/yomu` from `/tmp` with isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME` under `WAYLAND_DISPLAY=wayland-0`:
     - Bare launch (`timeout 4s`): ran 4 seconds cleanly (`EXIT=124`), zero panics or stderr errors.
     - Folder argument with spaces & Unicode (`"/tmp/.../テスト 漫画 vol 1"` containing `01.png`): launched cleanly (`EXIT=124`), imported the folder off the UI thread, generated `covers/`, and wrote `library.json` (`"title": "テスト 漫画 vol 1"`, `"kind": "Folder"`, `"page_count": 1`).
5. **Cross-Compilation Probe:**
   - Checked `cargo check --target x86_64-pc-windows-gnu` (target sysroot not installed in current dev shell).

---

## 2. Platform Verification Matrices

### Linux / Wayland Verification Matrix

| Area | Status | Evidence / Notes |
|---|---|---|
| Startup & window creation under Wayland | **PASS** | Launched under `WAYLAND_DISPLAY=wayland-0` (`EXIT=124`, zero errors/panics) |
| Launch outside repository (`/tmp`) | **PASS** | Executed from `/tmp` with isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME` |
| CLI `--version` / `--help` | **PASS** | Output verified for `yomu 26.11.0` |
| CLI folder import with spaces & Unicode | **PASS** | Imported `"テスト 漫画 vol 1"` -> `library.json` + `covers/` verified |
| XDG `--install-desktop` / `--uninstall-desktop` | **PASS** | Verified file creation, `gtk-update-icon-cache`, and removal |
| `.desktop` file validation (`desktop-file-validate`) | **PASS** | `nix build .#checks.x86_64-linux.desktop-file` exited `0` |
| Window decorations (SSD + CSD fallback) | **PARTIAL** | `WindowDecorations::Server` + `Decorations::Client` fallback verified in source; interactive compositor inspection not performed |
| Interactive resize, maximize, fullscreen | **UNVERIFIED** | No interactive GUI automation / visual screenshot inspection in headless CLI |
| Multi-monitor & fractional scaling | **UNVERIFIED** | Not tested across physical monitors/DPIs |
| Interactive keyboard/pointer/trackpad/pinch | **PARTIAL** | Covered via headless `gpui_kit::TestAppContext` (275 tests); not interactively driven in live Wayland window |
| Native file dialogs & drag-and-drop | **UNVERIFIED** | Portal file chooser / Wayland DnD not triggered interactively |
| Clipboard integration & suspend/resume | **UNVERIFIED** | Not tested in live session |

### Windows Verification Matrix

| Area | Status | Evidence / Notes |
|---|---|---|
| Native window decorations | **UNVERIFIED** | Windows host/sysroot unavailable (`x86_64-pc-windows-gnu` `core` missing) |
| File dialogs, DnD & path handling | **UNVERIFIED** | Source-level path normalization and `build.rs` `yomu.rc` / `yomu.ico` inspected |
| Packaging & GPU initialization | **UNVERIFIED** | Windows environment unavailable |

### macOS Verification Matrix

| Area | Status | Evidence / Notes |
|---|---|---|
| Transparent titlebar & traffic-light clearance | **UNVERIFIED** | `cfg!(target_os = "macos")` verified in `main.rs`, `sidebar.rs`, `toolbar.rs`; macOS host unavailable |
| Retina scaling, trackpad momentum, lifecycle | **UNVERIFIED** | macOS host unavailable |

---

## 3. GPU, Rendering, Accessibility & Packaging Findings

- **GPU & Rendering:** `Cargo.toml` uses `gpui-kit = 0.11.0` (`gpui-fast`) with `WindowBackgroundAppearance::Opaque` (`src/main.rs:1115`). Live Wayland launch initialized the window without wgpu/Vulkan errors; `nix/package.nix` wraps `$out/bin/yomu` with `LD_LIBRARY_PATH` including `wayland`, `libxkbcommon`, `vulkan-loader`, `libGL`, `fontconfig`, and `freetype`. Detailed GPU frame-time / VRAM profiling and software-fallback testing remain **UNVERIFIED** interactively.
- **Accessibility:** Audited `accessibility_label` usage across `src/ui/` (`reader.rs`, `sidebar.rs`, `toolbar.rs`, `settings_view.rs`, `details.rs`, `continue_reading.rs`, `components.rs`) and `src/app/views/library.rs`. Native GPUI Kit `Button`s, `Switch`es, and `Dialog`s carry explicit accessible labels and focus restoration on modal close; AT-SPI screen-reader traversal on live Linux was not run (**UNVERIFIED**).
- **Packaging:** `nix/package.nix` packages `yomu` (Wayland-first) and `yomu-x11` (`enableX11 = true`) cleanly from filtered sources (`Cargo.toml` v`26.11.0`, `LICENSE`, `packaging/yomu.desktop`, `assets/icons/*`, `assets/logo.png`). Minor observation: `AGENTS.md` still references `gpui-kit 0.9.0` while `Cargo.toml` is on `0.11.0` (documentation drift only; no code change needed). Also `--uninstall-desktop` leaves `gtk-update-icon-cache`'s `icon-theme.cache` in `icons/hicolor/` when refreshing caches (expected for shared hicolor directories).

---

## 4. Validation Results (`devenv shell`)

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **484 active tests passed**, 0 failed (lib: 209 passed, 2 ignored; bin: 275 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly |
| `nix build .#checks.x86_64-linux.desktop-file --no-link` | `0` | `desktop-file-validate` passed |
| Live Wayland launch (`WAYLAND_DISPLAY=wayland-0`) | `124` (timeout) | Ran 4s cleanly with Unicode/space CLI path import |

---

## 5. Remaining Limitations & Unverified Behavior

- Interactive visual/compositor inspection (screenshots, fractional scaling, multi-monitor, Wayland DnD, XDG portal file dialogs, AT-SPI screen reader, and GPU VRAM telemetry) was not performed in this CLI session.
- Windows and macOS runtime behavior remains **UNVERIFIED** due to running on Linux without Windows/macOS hosts or cross-compile sysroots.
