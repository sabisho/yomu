# Yomu — Architecture & Reliability Consistency Audit

**Audit Date:** 2026-11-30  
**Scope:** State ownership, UI-thread responsibilities, async lifecycle, persistence boundaries, and architectural invariants.

---

## Architectural Assessment

Yomu's three-tier boundary (`src/*.rs` Core Domain → `src/ui/` Presentation → `src/app/` + `src/main.rs` Orchestration) is **well-enforced overall**: `#![forbid(unsafe_code)]` is intact, background executors handle archive decoding/resizing/import/persistence, GPU textures are explicitly freed via `window.drop_image`, and 4-tier shutdown isolation is thoroughly implemented.

However, several architectural inconsistencies create **multiple sources of truth** and **dead or bypassed state**:

---

## Confirmed Architectural Findings

### `ARCH-01` (High) — Parallel `Yomu::overlay` State Machine Alongside GPUI Kit's Dialog Stack
- **Locations:**
  - `src/ui/overlays.rs:60-65` (`enum Overlay`)
  - `src/app/state.rs:178-179` (`overlay`, `confirm_return_to_settings`)
  - `src/app/actions.rs:192-225, 517-545, 590-630, 644-691`
  - `src/main.rs:255-355`
- **Details:** GPUI Kit's `Root` owns the actual rendered `Dialog` / `AlertDialog` stack (`window.open_dialog`, `window.open_alert_dialog`, `window.close_dialog`). Yomu maintains a parallel `self.overlay: Option<Overlay>` enum to track which dialog is open and intercept keys in `on_key` / `on_overlay_key`.
- **Risks:**
  - Every dialog path must manually synchronize `self.overlay` in `on_close`, `on_ok`, `on_cancel`, `close_overlay_window`, and `confirm_accept`.
  - `Overlay::Properties(PropertiesDialog)` stores `title` and `rows` in `Yomu::overlay` even though they are only ever read by `window.open_dialog`'s closure (hence `#[allow(dead_code)]` on `PropertiesDialog` in `src/ui/overlays.rs:48, 62`).
  - `Settings` is represented in **both** `Overlay::Settings` and `MainView::Settings` (`ARCH-02`).

### `ARCH-02` (High) — `Settings` Dual Representation (`Overlay::Settings` vs `MainView::Settings`)
- **Locations:**
  - `src/ui/sidebar.rs:29` (`MainView::Settings`)
  - `src/ui/overlays.rs:64` (`Overlay::Settings`)
  - `src/app/views/shell.rs:258, 399` (renders `render_settings_content` in main pane if `active_view == MainView::Settings`)
  - `src/app/keybindings.rs:95-110` (`on_library_key` handles `MainView::Settings`) vs `src/app/keybindings.rs:47-67` (`on_overlay_key` handles `Overlay::Settings`)
  - `src/app/state.rs:646-651` (`navigate_to(MainView::Settings)`)
- **Details:** In production, clicking Settings in the sidebar or pressing `Ctrl+,` calls `open_settings_window`, which opens `Overlay::Settings` via `window.open_dialog`. Yet `MainView::Settings` remains wired into `shell.rs`, `keybindings.rs`, and `state.rs` as a separate, unreachable-from-UI code path.

### `ARCH-03` (Medium) — Dead / Unconsumed State & Ignored Domain Flags
- **Locations:**
  1. `Yomu::toast` (`src/app/state.rs:160`, `src/main.rs:193, 205`): Written and cleared on a 5-second timer, but never rendered anywhere (`window.push_notification(Notification::info(...))` is used instead).
  2. `Yomu::importing_title` (`src/app/state.rs:166`, `src/app/import.rs:276, 317, 364, 375, 418`): Updated for every imported book, but never displayed in any UI view or status bar.
  3. `Yomu::theme_status` (`src/app/state.rs:154`, `src/app/theme_controller.rs:176, 185`): Populated on custom theme load/reload, but never rendered in Settings → Appearance or anywhere else.
  4. `menu::Item::danger` (`src/menu.rs:38, 116`): Computed in the domain layer, but ignored by `append_book_menu_entries` (`src/app/actions.rs:124-132`).

### `ARCH-04` (Medium) — Synchronous Filesystem `path.exists()` on the UI Thread in Context Menu & Reveal Action
- **Locations:**
  - `src/app/actions.rs:56` (`menu::book_menu(book, book.path.exists())` inside `build_book_context_menu`)
  - `src/app/actions.rs:487` (`Some(path) if path.exists() => cx.reveal_path(&path)`)
- **Invariant Violation:** `AGENTS.md` Rule 4 and `src/ui/AGENTS.md` prohibit synchronous filesystem metadata checks on the UI thread (especially noticeable on network mounts or sleeping HDDs when right-clicking).
- **Note:** `state.rs:521-553` (`check_details_cover`) and `reader_controller.rs:74` (`open_book`) already offload `exists()`/`metadata()` to `cx.background_executor()`.

### `ARCH-05` (Low) — Duplicate Guard & Stale `save_seq = 0` Argument
- **Locations:**
  - `src/main.rs:344-349`: Duplicate `if self.overlay.is_some() { return; }` in `open_settings_window`.
  - `src/app/views/library.rs:376`: `let save_seq = 0;` passed to `LibraryRowCache::is_valid`, making the `save_seq` field on `LibraryRowCache` (`src/ui/library_view.rs:218`) a permanent no-op.
  - `src/ui/library_view.rs:51-52`: `book_format_label` checks for `"pdf"` even though PDF is not a supported archive format.

### `ARCH-06` (Low) — Stale Documentation Version in `AGENTS.md`
- **Location:** `AGENTS.md` Section 4 ("Core Frameworks: GPUI Kit 0.9.0 (`gpui-kit = "=0.9.0"`, `gpui-fast = 0.1.13`...)") contradicts `Cargo.toml`/`Cargo.lock` (`gpui-kit = "0.11.0"`, `gpui-fast = "0.1.19"`) and Section 1 of `AGENTS.md`.
