# Yomu — Agent Coverage & Validation Report

---

## 1. Specialist Agent Coverage Matrix

| Agent | Focus Area | Primary Files & Modules Inspected | Findings Produced |
|---|---|---|---|
| **Agent 01** | Correctness & Hidden Bugs | `src/archive.rs`, `imaging.rs`, `layout.rs`, `library.rs`, `progress.rs`, `motion.rs`, `pagecache.rs`, `vim.rs`, `selection.rs`, `search.rs`, `menu.rs`, `util.rs`, `ui/reader_state.rs`, `app/{reader_controller,keybindings,actions,state,import,persistence}.rs`, `main.rs` | `BUG-01`..`BUG-06` |
| **Agent 02** | Concurrency & Async Execution | `src/app/{persistence,reader_controller,import,state,actions}.rs`, `app/views/shell.rs`, `main.rs`, `archive.rs`, `library.rs`, `progress.rs`, `pagecache.rs`, `ui/{cover_cache,reader_state}.rs` | `CONC-01`..`CONC-07` |
| **Agent 03** | Performance & Optimization | `Cargo.toml`, `src/main.rs`, `src/*.rs`, `src/app/*.rs`, `src/app/views/*.rs`, `src/ui/*.rs`, `vendor/gpui-component/src/skeleton.rs`, `vendor/gpui-fast-wgpu/src/{dynamic_textures,wgpu_atlas,wgpu_renderer}.rs` | `PERF-01`..`PERF-07` |
| **Agent 04** | Architecture & Design Robustness | `AGENTS.md`, `src/**/AGENTS.md`, all Tier 1 (`src/*.rs`), Tier 2 (`src/ui/*.rs`), and Tier 3 (`src/app/*.rs`, `src/main.rs`) modules | `ARCH-01`..`ARCH-10` |
| **Agent 05** | Complete UI/UX Audit | `src/main.rs`, `src/ui/{sidebar,toolbar,components,continue_reading,library_view,details,settings_view,overlays,reader,reader_state,theme,builtin_themes.toml}.rs`, `src/app/views/*.rs`, `keybindings.rs`, `actions.rs`, `menu.rs` | `UI-01`..`UI-23` |
| **Agent 06** | GPUI & Rendering Integration | `src/main.rs`, `src/app/*.rs`, `src/ui/*.rs`, `vendor/gpui-component/src/{root,virtual_list,scroll/scrollable,dialog/*,input/search}.rs`, `vendor/gpui-fast-wgpu/src/{wgpu_atlas,wgpu_renderer,fast/*}.rs` | `GPUI-01`..`GPUI-04` |
| **Agent 07** | Security & Input Validation | `Cargo.toml`, `Cargo.lock`, `build.rs`, `src/{archive,imaging,library,progress,util}.rs`, `src/ui/{theme,cover_cache}.rs`, `src/app/{desktop,import,theme_controller,persistence,state}.rs`, `vendor/unrar/src/*.rs` | `SEC-01`..`SEC-08` |
| **Agent 08** | Memory & Resource Lifecycle | `src/{pagecache,archive,imaging,library,layout}.rs`, `src/ui/{cover_cache,reader_state,reader,library_view}.rs`, `src/app/{reader_controller,state,import,actions,persistence}.rs`, `src/main.rs`, `vendor/gpui-fast-wgpu/src/*` | `MEM-01`..`MEM-07` |
| **Agent 09** | Code Reduction & Dead Code | Entire `src/` tree, `Cargo.toml`, `src/tests.rs` cross-references, `#[allow(dead_code)]` / `#[allow(unused)]` audit | `DEAD-01`..`DEAD-09` |
| **Agent 10** | Testing & Failure Resilience | `src/tests.rs` (12,480 LOC), all unit tests in `src/*.rs`, `src/ui/*.rs`, `src/app/*.rs`, `vendor/gpui-fast-wgpu/src/**/*tests*.rs` | `TEST-01`..`TEST-11` |
| **Agent 11** | Linux, Wayland & Input Platform | `Cargo.toml`, `build.rs`, `devenv.nix`, `flake.nix`, `nix/*.nix`, `packaging/*`, `src/main.rs`, `src/ui/{scroll,reader,toolbar,overlays,components}.rs`, `src/app/{desktop,keybindings,reader_controller,import,state}.rs`, `vendor/gpui-fast-wgpu/src/{wgpu_context,wgpu_renderer,wgpu_atlas,fast/native_gl}.rs` | `PLAT-01`..`PLAT-05` |
| **Agent 12** | Data, Import & Persistence | `src/{library,progress,archive}.rs`, `src/app/{persistence,import,actions,state,reader_controller}.rs`, `src/app/views/{library,settings}.rs`, `src/ui/{library_view,cover_cache}.rs` | `DATA-01`..`DATA-07` |
| **Phase 4** | Independent Verifier | All 16 Critical/High claims across `src/`, `vendor/unrar/`, `vendor/gpui-component/`, `vendor/gpui-fast-wgpu/` | 16/16 **CONFIRMED** |

---

## 2. Static & Dynamic Checks Executed

| Check | Status | Details |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | **PASS** | Exit 0 |
| `devenv shell cargo check --all-targets` | **PASS** | Exit 0 |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS** | Exit 0 |
| `devenv shell cargo test --all-targets` | **PASS** | Exit 0 — **524 active tests passed** (226 lib + 298 bin), 0 failed, 20 ignored |
| `devenv shell cargo build --release` | **PASS** | Exit 0 — `54M` binary built in 2m 19s |
| `devenv shell cargo audit` | **PASS** | Exit 0 — 866 crates, 0 vulnerabilities, 9 `unmaintained` transitive warnings |
| `devenv shell cargo tree -d --depth 1` | **PASS** | Exit 0 — inspected duplicate transitive crates |
| `devenv shell cargo test -p gpui-fast-wgpu` | **FAIL** | Exit 101 — missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |
| Live Wayland (`wayland-0`) Release Idle Check | **EXECUTED** | `EMPTY_LIB`: `173.6 MiB` RSS, `0` CPU ticks/3s; `CBZ_OPEN`: `174.9 MiB` RSS, `62` CPU ticks/3s |

---

## 3. Areas Not Covered / Unverified at Runtime

- **Tools Unavailable in `devenv`:** `cargo-deny`, `cargo-machete`, `cargo-udeps`, `cargo-bloat`, `vulkaninfo`.
- **Interactive Wayland Visuals & Input:** Automated pointer/keyboard GUI driving (`wtype`/`ydotool` + `grim` screenshot inspection) was not executed for interactive dialogs, CSD fallback on GNOME/Mutter, fractional HiDPI scaling, or OpenGL/GLES fallback rendering.
- **Non-Linux Platforms:** macOS and Windows builds and runtime behavior remain **UNVERIFIED** on this Linux-only host.
