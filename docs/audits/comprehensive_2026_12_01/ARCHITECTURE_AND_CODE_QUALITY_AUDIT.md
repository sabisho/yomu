# Yomu — Architecture and Code Quality Audit

**Scope:** Three-tier boundary integrity, coupling, state ownership, module sizing, dead code, and code-reduction opportunities across `src/`, `src/ui/`, `src/app/`, and `Cargo.toml`.

---

## 1. Three-Tier Boundary Assessment

- **Tier 1 (`src/*.rs`):** Clean at the crate import boundary (`src/lib.rs` has zero `gpui`/`gpui_kit` dependencies and enforces `#![forbid(unsafe_code)]`). However, `src/library.rs` (4,523 LOC) has accumulated 7 responsibilities and a bidirectional dependency cycle with `src/progress.rs` (`AUDIT-036`).
- **Tier 2 (`src/ui/`):** Eroded in two places:
  1. Domain grouping & sorting (`LibraryGroup`, `directory_groups`, `book_belongs_to_group`, `sort_groups`) live in `src/ui/library_view.rs` and are imported by Tier 3 (`AUDIT-021`).
  2. Mutable `Reader` session state lives in `src/ui/reader_state.rs` instead of Tier 3 (`AUDIT-022`).
- **Tier 3 (`src/app/`, `src/main.rs`):** `Yomu` has grown into a ~108-field struct split across 13 `impl Yomu` files (`AUDIT-020`), with Tier 3 directly constructing GPUI Kit widgets/modals (`AUDIT-039`), duplicating persistence state machines (`AUDIT-038`), mirroring GPUI Kit's dialog stack (`AUDIT-037`), and maintaining 6 ad-hoc `RefCell` caches (`AUDIT-040`).

---

## 2. Architecture Findings

| ID | Severity | Finding | Locations | Minimal Fix |
|---|---|---|---|---|
| `AUDIT-020` | **HIGH** | Monolithic `Yomu` (~108 fields) fragmented across 13 `impl Yomu` files | `src/app/state.rs:151-262`, `src/main.rs`, `src/app/*.rs` | Group fields into `pub(crate)` sub-structs; move `impl Yomu` out of `main.rs` |
| `AUDIT-021` | **HIGH** | Inverted tier dependency: grouping/sorting in `src/ui/library_view.rs`, duplicated with drift in `step_volume` | `src/ui/library_view.rs:330-564`, `src/app/reader_controller.rs:363-395` | Move grouping/sorting to Tier 1 (`src/library.rs`) and reuse in `step_volume` |
| `AUDIT-022` | **HIGH** | `Reader` session state mislocated in Tier 2 (`src/ui/reader_state.rs`) | `src/ui/reader_state.rs:47-948` | Move `reader_state.rs` to `src/app/` |
| `AUDIT-036` | **MEDIUM** | `src/library.rs` (4,523 LOC) overloaded + circular dependency with `src/progress.rs` | `src/library.rs`, `src/progress.rs` | Extract shared atomic-IO helpers; break `library <-> progress` cycle |
| `AUDIT-037` | **MEDIUM** | Mirrored `Yomu.overlay` state vs `Root` dialog stack + parallel `#[cfg(test)]` methods | `src/main.rs:315-448`, `src/app/actions.rs` | Centralize dialog open/close wrapper; unify test/prod methods |
| `AUDIT-038` | **MEDIUM** | Duplicated `library` vs `progress` persistence state machines (12 fields) | `src/app/state.rs:220-234`, `src/app/persistence.rs:33-316` | Extract `SaveChannel` struct |
| `AUDIT-039` | **MEDIUM** | Tier 3 (`actions.rs`, `views/shell.rs`, `views/library.rs`) builds GPUI Kit widgets/modals directly; `render_reader` in `main.rs` | `src/app/actions.rs`, `src/app/views/shell.rs`, `src/main.rs:724-897` | Move `render_reader` to `src/app/views/reader.rs`; extract pure modal/menu builders to `src/ui/` |
| `AUDIT-040` | **MEDIUM** | 6 ad-hoc `RefCell<Option<...>>` render caches with overlapping keys & `0.0` sentinel hack | `src/app/state.rs`, `src/main.rs`, `src/app/views/library.rs` | Share `LibraryViewKey` and separate logical rows from pixel `item_sizes` |
| `AUDIT-072` | **LOW** | Oversized orchestration functions (`sync_reader` 331 LOC, `on_wheel` 170 LOC, `render_reader` 174 LOC) | `src/app/reader_controller.rs`, `src/main.rs` | Extract cohesive private helpers |
| `AUDIT-073` | **LOW** | Silent `eprintln!` on startup & reload `themes.toml` errors | `src/app/state.rs:342-357`, `src/app/theme_controller.rs:171-175` | Surface via `pending_startup_toast` / `show_toast` |

---

## 3. Dead Code & Code-Reduction Opportunities (~380+ LOC Removable)

| ID | Severity | Target | Est. Reduction | Minimal Action |
|---|---|---|---|---|
| `AUDIT-054` | **MEDIUM** | `ConfirmAction::RemoveSelected` & `Yomu::remove_selected` (`src/ui/overlays.rs:21-23`, `src/app/actions.rs:972-975`) | ~12 LOC + `#[allow(dead_code)]` | Remove variant & method; update `src/tests.rs:6652` to `RemoveBooks` |
| `AUDIT-055` | **MEDIUM** | 5 unused `vim::Action` variants (`ZoomSet`, `SetRememberZoom`, `OpenSettings`, `QuitApp`, `SetTheme`), `set_remember_zoom`, `cycle_theme`, unreachable `CloseBook` branches (`src/vim.rs`, `src/app/keybindings.rs`) | ~90 LOC | Remove dead variants/arms or gate test helpers |
| `AUDIT-056` | **MEDIUM** | `Reader::animate` & ~10 unreachable `!animate` branches (`src/ui/reader_state.rs`, `src/app/reader_controller.rs`) | ~35 LOC | Remove `Reader::animate` & `!animate` branches (policy enforces always-on) |
| `AUDIT-084a` | **LOW** | `Reader::continuous_page_at` (`#[allow(dead_code)]`, `src/ui/reader_state.rs:502-512`) | ~12 LOC | Remove or gate `#[cfg(test)]` |
| `AUDIT-084b` | **LOW** | Unused `library.rs` pub helpers (`ThumbnailSize::next`, `CornerRounding::radius_xl_pixels`, test-only `sort_books`, `ensure_covers_for_jobs`, `import_paths`) | ~35 LOC | Remove unused methods; gate test-only helpers |
| `AUDIT-084c` | **LOW** | `Yomu::radius_lg_px`, `UiColors::is_light`/`is_dark`, unused fn params (`_data_dirs`, `_cx`, `_scroll_handle`, `_colors`, `_radius`) | ~33 LOC | Remove unused params & test-only helpers |
| `AUDIT-084d` | **LOW** | 20-closure boilerplate in `render_settings_view` / `render_settings_content` (`src/ui/settings_view.rs:46-75`, `src/app/views/settings.rs:38-210`) | ~115 LOC | Consolidate into single `SettingsAction` enum callback |
| `AUDIT-084e` | **LOW** | Empty `impl Drop for Yomu` (`src/app/persistence.rs:453-460`) & release-compiled `make_multi_page_cbr` (`src/archive.rs:1071-1133`) | ~70 LOC | Remove empty `Drop`; move `make_multi_page_cbr` to `#[cfg(test)]` |

**Dependency Check (`Cargo.toml`):** All declared dependencies are actively used. No unused dependencies found.
