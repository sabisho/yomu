# Yomu — Comprehensive Repository Deep Cleanup Report

**Date:** 2026-11-30  
**Scope:** Repository-wide dead code investigation, unused file & duplicate report removal, dependency verification, and staged cleanup under `#![forbid(unsafe_code)]`.

---

## 1. Initial Repository Health and Baseline

- **Starting HEAD:** `7cf525b` (`docs(audit): add GPUI Kit 0.11.0 native component audit, migration plan, and gap analysis`)
- **Working Tree:** Clean (`nothing to commit, working tree clean`)
- **Toolchain (`devenv shell`):** `rustc 1.99.0 (b940084d7 2026-09-28)`
- **Architecture:** Three-tier safe Rust 2024 codebase (`#![forbid(unsafe_code)]` in `src/lib.rs` and `src/main.rs`) on `gpui-kit = "=0.11.0"` (`gpui-fast = 0.1.19`).
- **Baseline Validation Results:**
  - `devenv shell cargo fmt --all -- --check`: exit `0`
  - `devenv shell cargo check --all-targets`: exit `0`
  - `devenv shell cargo clippy --all-targets --all-features -- -D warnings`: exit `0`
  - `devenv shell cargo test --all-targets`: exit `0` — **504 passed, 0 failed, 18 ignored** (`src/lib.rs`: 221 passed, 0 failed, 2 ignored; `src/main.rs`: 283 passed, 0 failed, 16 ignored)
- **Tooling Note:** `cargo-machete` is not installed in the `devenv` shell; dependency usage was verified manually via `cargo tree --depth 1` and repository-wide `rg` symbol searches.

---

## 2. Complete Cleanup Scope

The audit covered:
- All Rust modules in `src/` (Tier 1 domain, Tier 2 UI presentation, Tier 3 app orchestration, and tests)
- `Cargo.toml` direct dependencies, build-dependencies, dev-dependencies, feature flags (`x11`), and `[patch.crates-io]`
- `build.rs`, `flake.nix`, `devenv.nix`, `nix/package.nix`, `nix/home-manager.nix`, `.github/workflows/ci.yml`, `packaging/`, `resources/`, `assets/`, `noctalia/`, `design/`
- Root-level and `docs/` / `docs/audits/` markdown reports and historical artifacts
- `#[allow(dead_code)]`, `#[cfg_attr(test, allow(dead_code))]`, and `TODO` markers

User-owned `problems.md` was left completely untouched.

---

## 3. Files Deleted and Why

| File Deleted | Classification | Evidence & Rationale |
|---|---|---|
| `PHASE_6_5_GPUI_NATIVE_COMPLIANCE_AUDIT.md` | Exact Duplicate | Byte-for-byte identical copy of `docs/audits/PHASE_6_5_GPUI_NATIVE_COMPLIANCE_AUDIT.md` (`diff -q` confirmed identical). Canonical location is `docs/audits/`. |
| `PHASE_6_6_IMPLEMENTATION_REPORT.md` | Exact Duplicate | Byte-for-byte identical copy of `docs/audits/PHASE_6_6_IMPLEMENTATION_REPORT.md` (`diff -q` confirmed identical). Canonical location is `docs/audits/`. |

Links in `docs/agent-handoff.md` and `docs/audits/PHASE_6_6_IMPLEMENTATION_REPORT.md` were updated to reference the canonical `docs/audits/` paths.

---

## 4. Functions, Types, Modules, and Dependencies Removed

### Rust Code Removed (Stage 2)
1. `DataDirs::cache_size_bytes` (`src/library.rs`): Trivial 1-line wrapper around `try_cache_size_bytes().unwrap_or(0)` with 0 callers in production or tests.
2. `Library::clear_cover_cache` (`src/library.rs`): Trivial 1-line forwarding method to `dirs.clear_covers()` with 0 callers in production or tests.
3. `Library::ensure_covers_for_size` (`src/library.rs`): Unused method superseded by `ensure_covers_for_jobs_cancellable`; 0 callers in production or tests.
4. `library::import_paths_with_progress` (`src/library.rs`): Unused wrapper around `import_paths_with_progress_cancellable`; 0 callers in production or tests.
5. `DecodeAdmissionController::try_admit` (`src/pagecache.rs`): Compatibility alias for `try_admit_prefetch` with 0 production callers and 1 test caller (`src/tests.rs`), which was updated to call `try_admit_prefetch` directly.
6. Stale `#[allow(dead_code)]` on `LibraryGroup::name` (`src/ui/library_view.rs`): Removed; the field is actively read by `build_sidebar_collections` and `sort_groups`.

### Modules & Dependencies Removed
- **None.** All 12 modules in `src/lib.rs`, all submodules in `src/app/` and `src/ui/`, and all crates in `Cargo.toml` are actively used.

---

## 5. Redundant Code Simplified

- Replaced the single test call to `DecodeAdmissionController::try_admit` in `src/tests.rs` with `try_admit_prefetch` and removed the compatibility alias from `src/pagecache.rs`.
- Removed unused wrapper methods in `src/library.rs` (`cache_size_bytes`, `clear_cover_cache`, `ensure_covers_for_size`, `import_paths_with_progress`) rather than maintaining duplicate entry points.

---

## 6. Reference-Verification Evidence

Every candidate was verified across all targets before removal:
- **Exhaustive identifier scan:** Scanned all non-test `fn`, `struct`, `enum`, `trait`, `type`, `const`, and `static` definitions across `src/**/*.rs` as well as all `Yomu` and `Reader` struct fields and all enum variants.
- **Confirmed 0-reference items:** `rg -n` across `src/` confirmed zero callers for `cache_size_bytes`, `clear_cover_cache`, `ensure_covers_for_size`, and `import_paths_with_progress`.
- **Confirmed `try_admit` callers:** `rg -n "\btry_admit\b" src/` returned only its definition in `src/pagecache.rs` and one test call in `src/tests.rs`.
- **Confirmed duplicate files:** `diff -q` confirmed `PHASE_6_5_GPUI_NATIVE_COMPLIANCE_AUDIT.md` and `PHASE_6_6_IMPLEMENTATION_REPORT.md` in root were byte-for-byte identical to `docs/audits/PHASE_6_5_GPUI_NATIVE_COMPLIANCE_AUDIT.md` and `docs/audits/PHASE_6_6_IMPLEMENTATION_REPORT.md`.

---

## 7. Dependencies Retained Despite Appearing Unused, With Reasons

| Dependency | Reason Retained |
|---|---|
| `tikv-jemalloc-ctl = "0.7.0"` | Used in `src/app/reader_controller.rs` (`tikv_jemalloc_ctl::{background_thread, epoch}`) for Linux GNU jemalloc purge/telemetry. |
| `tikv-jemallocator = "0.7.0"` | Global allocator in `src/main.rs` (`cfg(all(target_os = "linux", target_env = "gnu"))`). |
| `embed-resource = "3"` (`[build-dependencies]`) | Used in `build.rs` when `CARGO_CFG_TARGET_OS == "windows"` to embed `resources/windows/yomu.rc` and `assets/yomu.ico`. |
| `zune-core = "0.5"` | Used directly in `src/imaging.rs` (`ColorSpace`, `DecoderOptions`) alongside `zune-jpeg`. |
| `x11` feature in `Cargo.toml` | Optional X11 fallback (`gpui-kit/x11`), used by `flake.nix` (`yomu-x11`), `nix/home-manager.nix`, and `.github/workflows/ci.yml`. |
| `vendor/gpui-component`, `vendor/unrar` | Actively patched in `Cargo.toml` (`[patch.crates-io]`) and required by `nix/package.nix`. |

---

## 8. Uncertain Candidates Deliberately Retained

| Candidate | Location | Reason Retained |
|---|---|---|
| `probe_page_dimensions` | `src/archive.rs` | 0 production callers, but actively exercised by 6 unit tests verifying single-page folder/ZIP/RAR probing and path-traversal rejection. |
| `make_multi_page_cbr` | `src/archive.rs` | Test fixture builder used by 12 unit tests in `src/archive.rs` and `src/tests.rs`. |
| `ProgressStore::remove_batch` | `src/progress.rs` | Public domain API with dedicated unit test `test_progress_remove_batch`. |
| `Reader::continuous_page_at` | `src/ui/reader_state.rs` | `#[allow(dead_code)]`, actively tested by `src/tests.rs` and `src/ui/reader_state.rs` continuous-layout tests. |
| `PropertiesDialog`, `Overlay::Properties`, `ConfirmAction::RemoveSelected` | `src/ui/overlays.rs` | `#[allow(dead_code)]` retained for UI integration test inspection and `Overlay` state tracking. |
| `custom_theme_path`, `theme_status`, `reload_custom_themes`, `built_in_theme_names` | `src/app/state.rs`, `src/app/theme_controller.rs`, `src/ui/theme.rs` | `#[cfg_attr(test, allow(dead_code))]` — actively used in non-test production builds. |
| `PHASE_1..7_IMPLEMENTATION_REPORT.md` (root) | Root directory | Distinct historical reports from Nov 29 (different content from `docs/audits/PHASE_1..7` dated Nov 25–27). Retained conservatively. |
| `docs/audits/stage_8*` investigation dirs | `docs/audits/` | Benchmark raw data, charts, and scripts referenced by Stage 8D–8F.1 audit reports. |
| `themes.example.toml` | Root directory | Embedded at compile time via `include_bytes!("../../themes.example.toml")` in `src/ui/theme.rs` and packaged by `nix/package.nix`. |
| `assets/yomu-banner.png`, `assets/yomu.icns`, `assets/yomu.ico`, `assets/icons/1024x1024.png` | `assets/` | Referenced by `README.md`, macOS/Windows packaging, `build.rs`, and `packaging/generate-icons.sh`. |

---

## 9. Exact Validation Commands and Results

All validation commands were executed inside `devenv shell` after the final code/doc edits:

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Cleanly formatted |
| `devenv shell cargo check --all-targets` | `0` | Zero errors or warnings |
| `devenv shell cargo check --bin yomu --features x11` | `0` | Optional X11 feature builds cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Zero Clippy warnings |
| `devenv shell cargo test --all-targets` | `0` | **504 passed, 0 failed, 18 ignored** (`src/lib.rs`: 221 passed, 2 ignored; `src/main.rs`: 283 passed, 16 ignored) |
| `git diff --check` | `0` | No whitespace or conflict-marker issues |

---

## 10. Remaining Cleanup Opportunities

- **Root-level audit/phase reports:** Root still contains historical `PHASE_1..7_IMPLEMENTATION_REPORT.md`, `NATIVE_COMPONENT_*.md`, `GESTURE_AUDIT_REPORT.md`, `PERFORMANCE_OPTIMIZATION_REPORT.md`, `READER_INTERACTION_REMEDIATION_REPORT.md`, `RELEASE_READINESS_REPORT.md`, `UI_UX_AUDIT_REPORT.md`, and `WAYLAND_RUNTIME_QA_REPORT.md`. If desired in a future housekeeping pass, these could be moved into `docs/audits/` or `docs/archive/` once any external links are verified.
- **Scroll fallback TODO:** `src/ui/scroll.rs` retains a `TODO` tracking upstream GPUI/GPUI Kit Linux/Windows momentum scrolling support; keep until upstream provides native kinetic inertia.

---

## 11. Final Git Status and Commit Information

- **Stage 2 Commit:** `5998911` (`chore(cleanup): remove unused library wrappers, try_admit alias, and stale allow(dead_code)`)
- **Stage 3 Commit:** `0c62b60` (`docs(cleanup): remove exact duplicate root reports and canonicalize links`)
- **Stage 4 Commit:** Recorded on `main` following this report.
