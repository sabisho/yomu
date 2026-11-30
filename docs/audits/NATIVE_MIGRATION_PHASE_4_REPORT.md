# Native GPUI Kit 0.11.0 Migration — Phase 4 Implementation Report

**Phase:** Phase 4 — Reader Help Overlay & Header Toolbar  
**Date:** 2026-11-30  
**Status:** Complete  

---

## 1. Read-Only Investigation & Decisions

### 1.1 Reader Help Overlay (`Dialog` / `Sheet` / `FocusTrapElement` vs Current Scrim)
- **Inspected:** `vendor/gpui-component/src/dialog/dialog.rs`, `vendor/gpui-component/src/root.rs`, `vendor/gpui-component/src/sheet.rs`, `gpui-base-0.11.0/src/focus_trap.rs`, `src/ui/overlays.rs:151-233`, `src/app/keybindings.rs:222-254, 612-831`.
- **Findings:**
  - `window.open_dialog(...)` and `window.open_sheet(...)` are imperative `Root`-level overlays (`WindowState.active_dialogs` / `active_sheet`) that take focus onto `ActiveDialog.focus_handle` and only bind `Escape` (`Cancel`) for dismissal.
  - Yomu's `reader.show_help` is a declarative state field on `Reader` (`render_reader` renders `help_overlay` whenever `reader.show_help` is true, including in tests that set `reader.show_help = true` directly), and `Yomu::on_key` handles `?`, `Escape`, and `q` while stopping propagation of all other keys (except `C-q`).
  - `FocusTrapElement::focus_trap(id, &FocusHandle)` (`gpui-base-0.11.0/src/focus_trap.rs:39`) traps Tab/Shift-Tab across focusable children of a container with its own `FocusHandle`; `help_overlay` is a read-only cheat-sheet with zero focusable child controls.
- **Decision:** Keep the declarative `help_overlay` scrim + `EffectTransition` + `Yomu::on_key` event-flow (100% preserving `?`, `Escape`, `q`, Vim isolation, and pointer/scroll occlusion), and migrate the manual `div()` shortcut rows inside `help_overlay` to native `Table` (`Table`, `TableBody`, `TableRow`, `TableCell`) with `Label` and `Tag`.

### 1.2 Reader Header (`Toolbar` & `ToolbarGroup`)
- **Inspected:** `vendor/gpui-component/src/toolbar.rs`, `src/ui/reader.rs:243-508`, `src/tests.rs:10848, 10861`.
- **Decision:** Wrap the three header sections inside `Toolbar::new("reader-toolbar").with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))` with three `ToolbarGroup`s (`reader-nav-group`, `reader-page-group`, `reader-view-group`), preserving the outer `.id("reader-top-hover-area").group("reader-top")` autohide container, `TOOLBAR_HEIGHT`, `CONTROL_HEIGHT_TOOLBAR`, and all `ElementId`s (`reader-back-btn`, `reader-header-prev-btn`, `reader-header-next-btn`, `reader-layout-toggle`, `reader-fit-toggle`, `reader-fullscreen-toggle`). Dropdown buttons remain on `.content(...)` because `DropdownMenuPopover<Button>` does not implement `Sizable`.

---

## 2. Files Modified

- `src/ui/overlays.rs` — Replaced manual `div()` shortcut rows in `help_overlay` with native `Table`, `TableBody`, `TableRow`, `TableCell`.
- `src/ui/reader.rs` — Structured `reader_header` controls using native `Toolbar` and `ToolbarGroup` while preserving `.group("reader-top")` autohide and sizing.
- `src/app/keybindings.rs` — Added focused test `test_reader_header_toolbar_and_help_overlay_roundtrip`.

---

## 3. Behavior Preserved

- `?` opens `help_overlay`; `Escape`, `?`, and `q` close it without closing the reader.
- Reader keyboard shortcuts, Vim motions, and pointer/scroll events remain blocked while `reader.show_help` is true.
- `reader-top` autohide hover behavior, dropdown menu open-state pinning (`header_menu_open`), and all existing element IDs are preserved.

---

## 4. Validation Results

All commands executed inside `devenv shell`:
- `cargo fmt --all -- --check`: exit code 0
- `cargo check --all-targets`: exit code 0
- `cargo clippy --all-targets --all-features -- -D warnings`: exit code 0
- `cargo test --all-targets`: exit code 0
  - `src/lib.rs`: 221 passed, 0 failed, 2 ignored
  - `src/main.rs`: 280 passed, 0 failed, 16 ignored (includes new `test_reader_header_toolbar_and_help_overlay_roundtrip`)
  - Total active tests: **501 passed, 0 failed**
- Wayland live visual appearance: **UNVERIFIED** (headless `TestAppContext` suite used).

---

## 5. Remaining Work

- Phase 5 (`gpui_kit::component::setting::Settings` evaluation) remains deferred and has not been started.
