# Yomu — Release Readiness Report

**Date:** 2026-11-29  
**Version:** `26.11.0`  
**Recommended Release Scope:** **Linux (Wayland-first, NixOS / `nix` flake / Cargo)**  
**Overall Recommendation:** **CONDITIONAL GO (Linux/Wayland)** — **NO-GO for Windows / macOS** until platform-specific builds and runtime tests are executed.

---

## 1. Overall Release-Readiness Assessment

Across Phases 1–7, all verified P0 data-loss, runtime-panic, integer-overflow, reader-freeze, and persistence-race bugs have been fixed and covered by deterministic regression tests (**484 active tests passing**, 0 failed). The release binary (`target/release/yomu`, 54 MiB stripped) builds cleanly and launches under a live Wayland compositor (`WAYLAND_DISPLAY=wayland-0`) with XDG desktop integration and `.desktop` validation passing.

---

## 2. Issue Classification Summary

### P0 — Release Blockers
- **None remaining** in audited Linux/Wayland codepaths. (All Phase 1–5 P0 issues—UTF-8 archive extension panic, `prefetch_order` overflow, unverified `ProgressStore::save` overwrite, future-schema `.corrupt` misclassification, non-atomic cover writes, autosave debounce race, stuck spread transitions, and open-book removal—are resolved and tested.)

### P1 — High Priority (Platform / Verification Gaps)
- **Windows & macOS unverified at runtime:** Neither OS was tested interactively or cross-compiled (`x86_64-pc-windows-gnu` sysroot unavailable).
- **Automated dependency advisory scan (`cargo-audit`) not run:** `cargo-audit` is not installed in the dev shell.

### P2 — Non-Blocking
- **Minor UI/doc polish:** Secondary views (`settings_view.rs`, `details.rs`, `continue_reading.rs`) still allocate per-frame display strings; `AGENTS.md` still references `gpui-kit 0.9.0` while `Cargo.toml` uses `0.11.0`; `README.md` still mentions `:animate off` / `YOMU_REDUCE_MOTION=1` despite the permanent-animation policy.
- **RAR single-page header probing:** `probe_page_dimensions` for RAR reads the full entry into memory (bounded by `MAX_PAGE_BYTES`).

### P3 — Future Improvements
- CB7 (7z) archive support.
- Upstream GPUI native Linux/Windows momentum scroll event migration.
- Zero-copy background persistence snapshots on autosave.

---

## 3. Supported Platforms & Verified Formats

- **Primary Target (Verified):** Linux (Wayland-native, NixOS flake `nix/package.nix`, `x86_64-linux` tested).
- **Secondary Targets (Unverified):** Windows and macOS (source-level `cfg` abstractions present; runtime unverified).
- **Archive & Image Formats (Verified via unit/integration tests):** CBZ, ZIP, CBR, RAR, and image folders; JPEG, PNG, WebP, GIF (including animated/static decode and SIMD scaling).

---

## 4. Packaging, Security & Data Recovery Status

- **Packaging & Installation:** `nix/package.nix` (`yomu` and `yomu-x11`), `packaging/yomu.desktop` (`desktop-file-validate` PASS), and `--install-desktop` / `--uninstall-desktop` CLI commands verified. `LICENSE` (MIT) matches `Cargo.toml`.
- **Security:** `#![forbid(unsafe_code)]` enforced across `src/lib.rs`, `src/main.rs`, `src/progress.rs`, and `src/app/`. Archive path traversal, symlink escape, and decompression bomb caps (`MAX_PAGE_BYTES = 256 MiB`, `MAX_PIXELS`) are tested. `unrar` C++ FFI is bounded by `read_bounded`.
- **Data Recovery & Compatibility:** `library.json` (v3) and `progress.json` (v1) use atomic temp+fsync+rename writes, stale `.tmp` cleanup, `.corrupt` collision-safe backups, pre-deserialization schema version checks (`UnsupportedVersion`), and unverified-overwrite guards.

---

## 5. Verification Matrix

| Category | Method | Status | Evidence |
|---|---|---|---|
| Core & UI automated tests | `devenv shell cargo test --all-targets` | **PASS** | 484 active tests passed (209 lib + 275 bin; 18 ignored) |
| Formatting, Check, Clippy | `cargo fmt --check`, `cargo check`, `cargo clippy -D warnings` | **PASS** | 0 errors, 0 warnings |
| Release build | `devenv shell cargo build --release` | **PASS** | 54 MiB stripped binary (`target/release/yomu`) |
| Live Wayland startup & CLI import | `WAYLAND_DISPLAY=wayland-0` from `/tmp` | **PASS** | Ran cleanly (`EXIT=124`), imported Unicode/space folder |
| Desktop entry & XDG install | `desktop-file-validate` + `--install-desktop` / `--uninstall-desktop` | **PASS** | Validated & cleanly installed/uninstalled |
| Interactive GUI / compositor visual | Manual Wayland window interaction & screenshots | **UNVERIFIED** | Not run in headless CLI session |
| Security advisory scan | `cargo-audit` | **UNVERIFIED** | Tool not installed in dev shell |
| Windows & macOS runtime | Native builds & execution | **UNVERIFIED** | Hosts/sysroots unavailable |

---

## 6. Explicit Recommendation

- **Linux / Wayland (`v26.11.0`):** **GO** (subject to a quick manual visual smoke test of interactive resize/DnD/portal dialogs on a live Wayland desktop before tagging).
- **Windows / macOS:** **NO-GO** until native builds and runtime smoke tests are completed on those platforms.
