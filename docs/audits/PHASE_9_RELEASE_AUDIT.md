# Phase 9 — Release Engineering, Packaging & Distribution Audit

**Date:** 2026-11-27  
**Repository:** `yomu` (`v26.11.0`, Rust 2024, GPUI Kit `0.11.0`, GPUI Fast `0.1.19`)  
**Scope:** Stage A read-only audit of Cargo/release configuration, CLI & Linux desktop integration, NixOS packaging, portable distribution options, licensing, and CI readiness.

---

## 1. Executive Summary

Yomu already has a solid foundation for Linux-first distribution:
- `Cargo.toml` defines `[profile.release]` (`lto = "thin"`, `codegen-units = 4`, `strip = true`), Wayland-first default features (`default = []`), and opt-in X11 (`x11 = ["gpui-kit/x11"]`).
- `nix/package.nix` and `flake.nix` provide a clean `buildRustPackage` derivation with `lib.fileset.toSource`, `LD_LIBRARY_PATH` wrapping, `.desktop` + hicolor icon installation, and `overlays.default`.
- `src/app/desktop.rs` embeds `logo.png`, 8 hicolor icon sizes (`16x16`–`512x512`), and `packaging/yomu.desktop` for `--install-desktop`.
- `devenv shell cargo audit` reports **0 security vulnerabilities** across 866 crate dependencies (only 9 `unmaintained` transitive warnings from upstream GPUI/zbus/cosmic-text dependencies).

However, the audit identified several concrete release-engineering and packaging gaps that should be addressed before wider distribution.

---

## 2. Findings & Prioritized Recommendations

### Priority 1 — Correctness, Licensing & Portability

1. **Missing `LICENSE` file in repository root**
   - `Cargo.toml` declares `license = "MIT"` and `nix/package.nix` declares `license = lib.licenses.mit`, yet no `LICENSE` file exists at the repository root.
   - Vendored crates (`vendor/gpui-component/LICENSE-APACHE`, `vendor/unrar/LICENSE-APACHE`, `vendor/unrar/LICENSE-MIT`) include their licenses, while the `unrar` C++ source has its own RAR unarchiving license terms.
   - **Action:** Add root `LICENSE` (MIT) and install it to `$out/share/licenses/yomu/LICENSE` in `nix/package.nix`.

2. **Non-portable `x86-64-v3` target CPU in `.cargo/config.toml`**
   - `.cargo/config.toml` sets `rustflags = ["-C", "target-cpu=x86-64-v3"]` for all `x86_64` builds.
   - `x86-64-v3` requires AVX2/FMA/BMI1/BMI2 (Haswell 2013+ / Excavator 2015+) and causes `SIGILL` crashes on older `x86_64` CPUs, generic Nix Hydra builders, and portable Linux tarballs.
   - **Action:** Remove the unconditional `target-cpu=x86-64-v3` flag from `.cargo/config.toml` so default release and Nix builds are portable across `x86_64` systems (developers who want native tuning can pass `RUSTFLAGS="-C target-cpu=native"` locally).

### Priority 2 — Linux Desktop Integration & CLI Completeness

3. **Incomplete `.desktop` entry (`packaging/yomu.desktop`)**
   - `Exec=yomu` lacks `%F`, preventing file managers from passing comic files/folders to Yomu.
   - Missing `MimeType=` associations (`application/vnd.comicbook+zip;application/vnd.comicbook-rar;application/x-cbz;application/x-cbr;`) and `Keywords=`.
   - **Action:** Update `packaging/yomu.desktop` with `Exec=yomu %F`, `MimeType=...`, and `Keywords=...`, and validate with `desktop-file-validate`.

4. **Missing CLI flags & file-opening support (`src/main.rs`)**
   - Currently supports only `--install-desktop` / `--install-icons` (`--force`) and `--vim` / `--vim-mode`.
   - Missing `--help` / `-h`, `--version` / `-V`, `--uninstall-desktop`, and positional file/directory path arguments (`yomu path/to/comic.cbz`).
   - **Action:** Add clean CLI argument parsing for `--help`, `--version`, `--uninstall-desktop`, and positional paths (queueing valid paths for `import_paths` on window startup).

5. **Missing desktop uninstall & MIME database refresh (`src/app/desktop.rs`)**
   - `install_desktop_integration_to` installs `.desktop` and icons and runs `gtk-update-icon-cache`, but does not run `update-desktop-database` and has no clean uninstall counterpart.
   - **Action:** Add `uninstall_desktop_integration_to` / `uninstall_desktop_integration` (removing only `yomu.desktop`, `pixmaps/yomu.png`, and hicolor `yomu.png` icons — never touching `$XDG_DATA_HOME/yomu/library.json` or user comic files) and run `update-desktop-database` best-effort on install/uninstall.

### Priority 3 — NixOS Packaging & Home Manager Readiness

6. **`nix/package.nix` unconditionally pulls X11 runtime libraries**
   - `runtimeLibs` includes `libxcb`, `libx11`, `libxcursor`, `libxi`, `libxrandr` even when the `x11` feature is off.
   - **Action:** Parameterize `nix/package.nix` with `enableX11 ? false`, pass `buildFeatures = lib.optionals enableX11 [ "x11" ];`, and include X11 `runtimeLibs` only when `enableX11` is true.

7. **`flake.nix` enhancements**
   - Stale comment on line 28 references `GPUI Kit 0.9.0`.
   - No `yomu-x11` package output and no reusable `homeManagerModules.default`.
   - **Action:** Update stale comment, expose `packages.yomu-x11`, and add a minimal, reusable `homeManagerModules.default` (`programs.yomu.{enable, package, enableX11}`) without touching the user's personal NixOS configuration.

8. **`Cargo.toml` metadata completeness**
   - Add `readme`, `keywords`, and `categories` (keeping `version = "26.11.0"`, `license = "MIT"`, and all dependencies unchanged).

### Priority 4 — Portable Distribution & CI Workflows

9. **Portable Linux distribution format decision**
   - **Recommended:** A lightweight, reproducible tarball packaging script (`packaging/make-tarball.sh`) producing `yomu-<version>-linux-<arch>.tar.gz` containing the stripped binary, `packaging/yomu.desktop`, `assets/icons/`, `assets/logo.png`, `LICENSE`, and `README.md`.
   - **Deferred (unjustified complexity):** AppImage, Flatpak, `.deb`, and `.rpm` are omitted for now because Yomu relies on host Vulkan/Wayland/OpenGL drivers and has no automated PPA/Flathub publishing setup.

10. **CI & Future Release Readiness**
    - No `.github/workflows/` currently exists.
    - **Action:** Add `.github/workflows/ci.yml` covering `cargo fmt --check`, `cargo check --all-targets`, `cargo check --bin yomu --features x11`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --lib`, `desktop-file-validate`, and Nix flake check.
