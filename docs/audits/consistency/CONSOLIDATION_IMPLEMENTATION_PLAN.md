# Yomu — Consolidation Implementation Plan

**Audit Date:** 2026-11-30  
**Status:** Phases 1–5 Completed (`PHASE_4_FINAL_VERIFICATION_REPORT.md`, `PHASE_5_IMPLEMENTATION_REPORT.md`)

---

## Phase 1: Architectural & Behaviour Foundations (High Priority) — **COMPLETED**

### 1.1 Fix Settings Modal & Sidebar Collections Scrolling (`BEH-01`, `BEH-02`, `NAT-05`)
- **Files:** `src/ui/settings_view.rs`, `src/app/views/shell.rs`, `src/main.rs`
- **Changes:**
  - Either attach `PlatformScrollController` handling inside `SettingsModal` (`src/main.rs`) and `collections-scroll` (`src/app/views/shell.rs`), or enable `.scroll_wheel(true)` on `ScrollBounce` / `overflow_y_scrollbar` where `shell.rs` `main-view-content` does not intercept wheel events.
  - Guard `check_stillness_timeout` in `Yomu::render` (`src/main.rs:847`) so it only runs when `library_scroll_controller.is_awaiting_release()`.
- **Acceptance Criteria:**
  - Mouse wheel and trackpad scrolling work in Settings modal and Sidebar Collections on Linux/Windows without double-scrolling on macOS.
  - Library, Group, Continue Reading, and Details keep identical kinetic inertia.

### 1.2 Unify `Settings` & `Overlay` State Ownership (`ARCH-01`, `ARCH-02`, `ARCH-05`)
- **Files:** `src/ui/sidebar.rs`, `src/ui/overlays.rs`, `src/app/views/shell.rs`, `src/app/state.rs`, `src/app/keybindings.rs`, `src/main.rs`
- **Changes:**
  - Remove dead `MainView::Settings` variant (or unify Settings routing) so Settings has a single source of truth (`Overlay::Settings`).
  - Remove duplicate `if self.overlay.is_some()` check in `src/main.rs:347`.
  - Remove unused `PropertiesDialog` payload fields or stop storing redundant `rows` in `Overlay::Properties`.
- **Acceptance Criteria:**
  - `cargo test --all-targets` passes; Settings opens/closes/escapes via one code path.

---

## Phase 2: Native GPUI Kit & Design System Alignment — **COMPLETED**

### 2.1 Migrate `help_overlay` to Native `Dialog` (`NAT-01`, `BEH-05`)
- **Files:** `src/ui/overlays.rs`, `src/ui/reader.rs`, `src/app/keybindings.rs`
- **Changes:**
  - Replace custom scrim `div().occlude()` in `help_overlay` with `window.open_dialog(cx, ...)` (matching `Properties`, `Series`, `Settings`).
  - Add `Overlay::Help` (or reader help dialog state) with consistent `Esc` / `?` / `q` dismissal and focus restoration.
- **Acceptance Criteria:**
  - Reader `?` help dialog uses GPUI Kit `Dialog` animation, backdrop occlusion, and focus restoration.

### 2.2 Centralize Design Tokens in Settings & Details (`DES-01`, `DES-02`, `DES-04`, `DES-05`)
- **Files:** `src/app/views/settings.rs`, `src/ui/settings_view.rs`, `src/app/views/details.rs`, `src/ui/details.rs`, `src/ui/sidebar.rs`, `src/ui/reader.rs`, `src/ui/continue_reading.rs`
- **Changes:**
  - Pass `px(self.radius_px())` to `SettingsViewProps` and replace hardcoded `px(8.)`/`px(6.)` in `settings_card`, `macos_dropdown_button`, and `render_tab_advanced` with `props.radius` / `button_radius(...)`.
  - Pass `border_px` to `MangaDetailsProps` and replace hardcoded `.border_1()` in `src/ui/details.rs`.
  - Use `button_radius` consistently on `collections-sort-btn`, `lateral_turners`, `hero-continue-btn`, and `details-continue-btn`.
- **Acceptance Criteria:**
  - Changing `CornerRounding` (`None`/`Standard`/`Rounded`) and `BorderSize` (`None`/`Thin`/`Thick`) updates all screens uniformly.

---

## Phase 3: Logic Deduplication & Dead-State Cleanup — **COMPLETED**

### 3.1 Extract Shared Domain & View Helpers (`DUP-01`, `DUP-02`, `DUP-03`, `DUP-05`, `DUP-07`)
- **Files:** `src/library.rs`, `src/ui/library_view.rs`, `src/app/views/library.rs`, `src/main.rs`, `src/app/import.rs`, `src/app/state.rs`, `src/app/keybindings.rs`, `src/ui/overlays.rs`, `src/ui/settings_view.rs`
- **Changes:**
  - `DUP-01`: Extract subtitle formatting helpers in `src/ui/library_view.rs` (fixing `"1 volume"` singularization in list rows).
  - `DUP-02`: Extract `Yomu::filtered_books_in_current_view` shared by `current_view_order_shared` and `render_all_manga_view`.
  - `DUP-03`: Extract shared async cover-cache-size scan helper in `src/app/import.rs` / `state.rs`.
  - `DUP-05`: Add `PageSpreadOverride::next(self)` in `src/library.rs` and reuse in `keybindings.rs`.
  - `DUP-07` & `BEH-03`: Unify shortcut reference data between `HELP` and `render_tab_shortcuts`, and make `reader_header`/`lateral_turners` tooltips respect `vim_mode`.

### 3.2 Clean Up Dead State & UI-Thread I/O (`ARCH-03`, `ARCH-04`, `BEH-08`)
- **Files:** `src/app/state.rs`, `src/main.rs`, `src/app/actions.rs`, `src/app/import.rs`, `src/ui/library_view.rs`
- **Changes:**
  - Remove dead `Yomu::toast` field (keep `window.push_notification`), or wire `importing_title` / `theme_status` if desired.
  - Wire `item.danger` in `append_book_menu_entries` (if supported by `PopupMenuItem`) or remove unused `danger` field.
  - Offload `book.path.exists()` in `build_book_context_menu` or cache availability asynchronously (`ARCH-04`).
  - Remove dead `"pdf"` branch in `book_format_label` and unused `save_seq` param in `LibraryRowCache::is_valid`.

---

## Verification Requirements (Every Phase)

1. `devenv shell cargo fmt --all -- --check` (exit 0)
2. `devenv shell cargo check --all-targets` (exit 0)
3. `devenv shell cargo clippy --all-targets --all-features -- -D warnings` (exit 0)
4. `devenv shell cargo test --all-targets` (all 391+ active tests pass)
5. Manual runtime check on Wayland/X11 for Settings modal scrolling, Sidebar Collections scrolling, `help_overlay` dialog, and `CornerRounding::None` / `BorderSize::None` visual appearance.
