# Phase 9 — Release Engineering, Packaging & Distribution Implementation Report

**Date:** 2026-11-27  
**Repository:** `yomu` (`v26.11.0`, Rust 2024, GPUI Kit `0.11.0`, GPUI Fast `0.1.19`)  
**Audit Reference:** [PHASE_9_RELEASE_AUDIT.md](PHASE_9_RELEASE_AUDIT.md)

---

## 1. Summary of Changes

### Stage B — Cargo, Licensing & Portable Build Configuration
- **[LICENSE](file:///home/sabisho/Projects/yomu/LICENSE):** Added MIT license file at repository root to match `Cargo.toml` and `nix/package.nix`.
- **[Cargo.toml](file:///home/sabisho/Projects/yomu/Cargo.toml):** Added `readme`, `keywords`, and `categories` package metadata while preserving `version = "26.11.0"`, Wayland-first `default = []`, and opt-in `x11 = ["gpui-kit/x11"]`.
- **[.cargo/config.toml](file:///home/sabisho/Projects/yomu/.cargo/config.toml):** Removed the unconditional `-C target-cpu=x86-64-v3` flag so default release, Nix, and portable Linux builds run safely on all `x86_64` CPUs without `SIGILL` crashes (local native tuning remains available via `RUSTFLAGS="-C target-cpu=native"`).

### Stage C — CLI & Linux Desktop Integration
- **[packaging/yomu.desktop](file:///home/sabisho/Projects/yomu/packaging/yomu.desktop):** Updated `Exec=yomu %F` for file-manager argument passing, added `MimeType=application/vnd.comicbook+zip;application/vnd.comicbook-rar;application/x-cbz;application/x-cbr;`, and added `Keywords=manga;comic;cbz;cbr;reader;`.
- **[src/app/desktop.rs](file:///home/sabisho/Projects/yomu/src/app/desktop.rs):**
  - Added `uninstall_desktop_integration_to` and `uninstall_desktop_integration` to cleanly remove `.desktop` and icons from `$XDG_DATA_HOME` without touching user library data (`$XDG_DATA_HOME/yomu/library.json`) or comic files.
  - Extracted `refresh_desktop_caches` to run `gtk-update-icon-cache` and `update-desktop-database` best-effort on install/uninstall.
  - Updated and added unit tests covering `Exec=yomu %F`, `MimeType=`, and install/uninstall preservation of `library.json`.
- **[src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs):**
  - Added `parse_cli_args`, `print_cli_help`, `-h`/`--help`, `-V`/`--version`, `--uninstall-desktop`, and positional comic file/folder path arguments (queued for `import_paths` on window startup).
  - Added unit tests in `cli_tests` covering flags, `--` separator, and desktop commands.

### Stage D — NixOS Packaging & Home Manager Module
- **[nix/package.nix](file:///home/sabisho/Projects/yomu/nix/package.nix):** Parameterized with `enableX11 ? false`, keeping Wayland-first `runtimeLibs` by default and enabling `--features x11` + X11 `runtimeLibs` only when `enableX11 = true`. Installs `LICENSE` to `$out/share/licenses/yomu/LICENSE`.
- **[nix/home-manager.nix](file:///home/sabisho/Projects/yomu/nix/home-manager.nix):** Added a minimal, reusable Home Manager module (`programs.yomu.{enable, enableX11, package, defaultMimeAssociations}`).
- **[flake.nix](file:///home/sabisho/Projects/yomu/flake.nix):** Updated stale `GPUI Kit 0.9.0` comment, exposed `packages.yomu-x11`, added `homeManagerModules.default`, and added `checks.desktop-file` (`desktop-file-validate`).

### Stage E & G — Portable Distribution & CI Readiness
- **[packaging/make-tarball.sh](file:///home/sabisho/Projects/yomu/packaging/make-tarball.sh):** Added reproducible Linux release tarball script producing `dist/yomu-<version>-linux-<arch>.tar.gz` + `.sha256`.
- **[.github/workflows/ci.yml](file:///home/sabisho/Projects/yomu/.github/workflows/ci.yml):** Added CI workflow covering `desktop-file-validate`, `cargo fmt --check`, `cargo check --all-targets`, `cargo check --bin yomu --features x11`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, and Nix flake/desktop-file checks.

---

## 2. Verification Results

All checks ran after the final code edits and exited with code `0`:

| Check | Result |
| --- | --- |
| `devenv shell cargo check --all-targets` | Exit `0` |
| `devenv shell cargo check --bin yomu --features x11` | Exit `0` |
| `devenv shell cargo fmt --all -- --check` | Exit `0` |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | Exit `0` |
| `devenv shell cargo test --all-targets` | Exit `0` — **459 active tests passed** (`197` lib + `262` bin; `18` ignored: `2` lib + `16` bin; `477` total) |
| `devenv shell cargo build --release --bin yomu` | Exit `0` (`target/release/yomu`, `54M`, stripped, zero direct X11 linkage via `ldd`) |
| Clean CLI & XDG install/uninstall test | Exit `0` (`--version`, `--help`, `--install-desktop`, `--force`, `--uninstall-desktop` in temp `XDG_DATA_HOME`, `library.json` preserved) |
| `./packaging/make-tarball.sh --no-build` | Exit `0` (`yomu-26.11.0-linux-x86_64.tar.gz` + `sha256sum -c` `OK`) |
| `nix-instantiate --parse nix/package.nix nix/home-manager.nix flake.nix` | Exit `0` |
| `nix build .#checks.x86_64-linux.desktop-file --no-link` | Exit `0` (`desktop-file-validate` passed) |

**Unverified in this session:**
- Full `nix build .#yomu` (full Nix sandbox Rust package build) and interactive GUI launch outside `devenv shell` / Wayland compositor rendering were not executed in this session.
