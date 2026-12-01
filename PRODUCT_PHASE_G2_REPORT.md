# Yomu — Phase G.2 Implementation Report: Keyboard Navigation

**Date:** 2026-12-01  
**Scope:** Library keyboard navigation (`Arrows`, `h/j/k/l` in Vim mode, `Home`/`End`, `Enter`, `x`) and Reader Next/Previous Volume navigation (`]` / `[`).

---

## 1. Library Keyboard Navigation

- **State & Visual Focus ([`src/app/state.rs`](file:///home/sabisho/Projects/yomu/src/app/state.rs), [`src/ui/library_view.rs`](file:///home/sabisho/Projects/yomu/src/ui/library_view.rs)):**
  - Added `LibraryFocus { Book(String), Group(String) }` and `focused_library_item: Option<LibraryFocus>` on `Yomu`.
  - Added `is_focused: bool` to `BookCardProps`, `render_book_list_row`, `render_folder_card`, and `render_folder_list_row` (rendering an accent focus border distinct from selection tint/checkbox).
- **Navigation, Activation & Selection ([`src/app/views/library.rs`](file:///home/sabisho/Projects/yomu/src/app/views/library.rs), [`src/app/keybindings.rs`](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs)):**
  - `library_nav_items()` flattens `LibraryRowCache.rows` (matching active sort, filter, grouping, and `open_group`, with `current_view_order_shared()` fallback), respecting grid `cols` for vertical movement and scrolling `library_scroll` / `group_scroll` via `scroll_to_item(..., ScrollStrategy::Nearest)`.
  - `Arrows` (always) and `h/j/k/l` (when `vim_mode == true`) move focus; `Home`/`End` jump to edges; `Enter` opens the focused book or enters the focused series/folder; `x` toggles selection of the focused item (falling back to `order.first()` only when unfocused); `Esc`/`Backspace` clears selection -> focus -> open group.
  - Empty libraries, empty search results, and active `search_active` / `overlay` text inputs are handled safely without stealing keys or panicking.

---

## 2. Reader Next / Previous Volume Navigation

- **Volume Resolution & Boundaries ([`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)):**
  - Added `step_volume(&mut self, forward: bool, window, cx)`: collects books sharing `series` (or parent directory when `series` is unset), sorts deterministically via `natural_cmp(&a.title, &b.title).then_with(|| a.id.cmp(&b.id))`, and never crosses into unrelated series.
  - At boundaries, shows `"Already at the first volume"`, `"Already at the last volume"`, or `"No other volumes in this series"` HUD without closing the current book.
  - Preserves outgoing progress (`save_progress`), cleans up active textures (`open_book` -> `cleanup_current_reader`), and handles missing/removed files safely via `open_book`'s async check.
- **Shortcuts & Help Overlay ([`src/app/keybindings.rs`](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs), [`src/ui/overlays.rs`](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs)):**
  - Bound `]` (next volume) and `[` (previous volume) in both Vim and standard reader modes and updated `HELP_VIM`, `HELP_STANDARD`, and `app_shortcuts`.

---

## 3. Tests & Complete Validation Results (`devenv shell`)

- **Targeted Tests (`task-1068`):**
  - `tests::test_phase_g2_library_keyboard_navigation_and_selection`: **ok**
  - `tests::test_phase_g2_reader_next_prev_volume_and_boundaries`: **ok**
- **Full Validation Matrix:**
  - `cargo fmt --all -- --check`: **exit 0**
  - `cargo check --all-targets --all-features`: **exit 0**
  - `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
  - `cargo test --all-targets`: **517 passed, 0 failed** (`223` lib + `294` bin; `20` ignored benchmarks; `537` total)
  - `cargo build --release`: **exit 0**
- **Limitations:** Visual appearance of focus rings and volume-boundary HUDs on a live Wayland compositor was verified via `TestAppContext` rather than live compositor screenshots.
