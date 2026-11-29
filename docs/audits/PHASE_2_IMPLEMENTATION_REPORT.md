# Phase 2: Stability & Functional Bug Fixes — Implementation Report

**Status:** Completed  
**Scope:** Keyboard/focus handling, dialogs & overlays, reader navigation & scroll, library selection & toolbar, and remaining stability/error-handling bugs.

---

## 1. Bugs Investigated & Root Causes

### Batch 1 & 2 — Keyboard, Focus, Dialogs & Overlays
1. **Key propagation leak through open overlays & reader help (`src/app/keybindings.rs`, `src/main.rs`)**
   - *Root Cause:* `Yomu::on_key` returned early when `self.overlay.is_some()` or `reader.show_help` was active without calling `cx.stop_propagation()`. Global `None`-context bindings (`Ctrl+,` → `OpenSettings`, `Ctrl+B` → `ToggleSidebar`) still fired. Pressing `Ctrl+,` while Settings was open closed it in `on_overlay_key` and immediately re-opened it in `OpenSettings`. `ToggleSidebar` also lacked an `overlay.is_none()` guard.
   - *Fix:* Added `cx.stop_propagation()` in `on_key` when `self.overlay.is_some()` or `reader.show_help` (preserving `C-q` for Quit), guarded `ToggleSidebar` with `this.overlay.is_none()`, and guarded `open_settings_window` against opening on top of non-Settings overlays.
2. **Series dialog focus loss on Save / Enter (`src/app/actions.rs`)**
   - *Root Cause:* `open_series_dialog` focused `input`'s `FocusHandle` *before* `window.open_dialog`, causing `Root::open_dialog` to record the soon-to-be-unmounted `input` as `previous_focused_handle`. Additionally, `PressEnter` and `Save` called `save_series_dialog` (which cleared `self.overlay`) before `window.close_dialog`, causing `on_close` to skip `window.focus(&this.focus_handle, cx)`.
   - *Fix:* Removed the pre-`open_dialog` focus call on `input` (relying on `initial_focus` inside the dialog builder) and updated `on_close` to always restore focus to `&this.focus_handle`.
3. **Confirm & Properties dialogs missing `on_overlay_key` shortcuts (`src/app/actions.rs`)**
   - *Root Cause:* `Root::open_dialog` focuses the dialog layer's own handle, so `Yomu::on_overlay_key` (`y`, `n`, `q`, `space`, `escape`) was bypassed for `Confirm` and `Properties` dialogs.
   - *Fix:* Focused `yomu.read(cx).focus_handle` on `initial_focus` in `open_properties_dialog` and `show_confirm_alert_on_window` (matching `show_settings_dialog_on_window`).
4. **Vim `Ctrl+Shift+=` (`Ctrl++`) & non-Vim `i` / library navigation (`src/vim.rs`, `src/app/keybindings.rs`)**
   - *Root Cause:* `Vim::feed` did not match `"C-S-="` / `"C-S-+"` produced by `key_token`; non-Vim reader mode omitted `"i"` (`show_info`); `on_library_key` mutated `search_active = false` without `cx.notify()` and blocked `Escape` / `Backspace` / `Delete` on non-`AllManga` views.
   - *Fix:* Added `"C-S-=" | "C-S-+"` in `Vim::feed`, `"i"` in non-Vim reader mode, and selection-clear / back-navigation / `Delete` handling for `ContinueReading`, `Details`, and `Settings` in `on_library_key`.
5. **Investigated & Verified Non-Issue (`Overlay::Settings` + `Confirm` stack):** Inspected `Root::open_dialog` / `close_dialog_internal` in `vendor/gpui-component/src/root.rs`. `active_dialogs` is a stack and `close_dialog` pops only the topmost dialog, so `Confirm` pushed on top of `Settings` leaves `Settings` open underneath when `Confirm` closes.

### Batch 3 — Reader Navigation, Scrolling & Cache Policy
6. **`Reader::settle` consuming `arrive` prematurely in continuous mode (`src/ui/reader_state.rs`)**
   - *Root Cause:* `settle` called `self.arrive.take()` before `pages` and the target page's `orig_sizes` entry were populated, applying placeholder `(2, 3)` offsets and overwriting `self.page` from stale `mid_y`.
   - *Fix:* Gated `arrive.take()` and `mid_y` page-recomputation on `self.pages.is_some()` and `(self.orig_sizes.get(page).is_some() || self.failed.contains_key(&page))`.
7. **Trackpad back-swipe bypassing navigation history & overlay scroll leak (`src/app/views/shell.rs`)**
   - *Root Cause:* `pop_main_view` hardcoded `MainView::AllManga` and `open_group = None` instead of calling `navigate_back` / `exit_group`; wheel events reached `library_scroll_controller` even when `overlay.is_some()`.
   - *Fix:* Delegated `pop_main_view` to `navigate_back(cx)` / `exit_group(cx)` and gated `library_scroll_controller.handle_wheel` on `this.overlay.is_none()`.
8. **Reader hover areas occluding zoomed page drags & blank continuous decode slots (`src/ui/reader.rs`)**
   - *Root Cause:* Invisible `reader-top-hover-area` and `reader-prev/next-hover-area` containers had `.occlude()` and `stop_propagation` even at `opacity(0.0)`, and continuous mode rendered nothing for decoding pages.
   - *Fix:* Removed `.occlude()` and mouse `stop_propagation` from the invisible outer hover containers (buttons still handle clicks), and added a subtle themed `Spinner` placeholder for decoding continuous pages.
9. **Reader controller timer flags & keep-range clamp (`src/app/reader_controller.rs`)**
   - *Fix:* Reset `reader_stillness_timer_active` and `reader_swipe_timer_active` in `cleanup_current_reader()`, and clamped single-page `keep` end to `pages_len.saturating_sub(1)`.
10. **Motion & PageCache edge cases (`src/motion.rs`, `src/pagecache.rs`)**
    - *Fix:* Replaced 4 non-saturating `Instant::duration_since` calls in `KineticScroll` with `saturating_duration_since`; rejected non-finite velocities in `InertialScroll::new`; enforced `prefetch_cap` (`75%`) in `DecodeReservation::adjust` for prefetch reservations with `checked_add`; prevented `plan_eviction_with_keep` from evicting `current` or overflowing `total`.

### Batch 4 — Library Selection, Destructive Actions & Toolbar
11. **Stale `Selection::anchor` when `toggle` empties selection (`src/selection.rs`)**
    - *Fix:* Cleared `self.anchor = None` when `toggle` removes the last selected ID.
12. **Bulk `MarkUnread` missing confirmation & group context menu clearing selection (`src/app/actions.rs`, `src/ui/overlays.rs`)**
    - *Fix:* Added `ConfirmAction::MarkUnreadBooks(Vec<String>)` and prompted for confirmation when bulk/group `MarkUnread` would reset existing progress; fixed singular/plural toast counts and empty-ID no-ops; preserved selection on right-click in `build_group_context_menu` when any group member is already selected.
13. **Toolbar selection overflow on narrow windows (`src/ui/toolbar.rs`)**
    - *Fix:* Switched the right toolbar container from `flex_1()` to `flex_none()` when `selection_count > 0` so selection controls do not clip/overflow.

### Batch 5 — Remaining Stability & Error Handling
14. **Uncancellable `clear_thumbnail_cache` (`src/app/import.rs`)**: Wired a fresh `cover_gen_cancel` token into `ensure_covers_for_jobs_cancellable`.
15. **Shared `save_error_notified` flag & `request_quit` flag (`src/app/state.rs`, `src/app/persistence.rs`)**: Added dedicated `progress_save_error_notified` for `progress.json` saves and set `library_saved_once = true` on successful quit save.
16. **Theme controller classification & fallback (`src/app/theme_controller.rs`)**: Checked `custom_themes.contains_key` before built-in name prefixes in `apply_theme`, and re-resolved theme mode/scheme via `resolve_theme_name` when an active custom theme is removed.
17. **HUD quit guard (`src/main.rs`)**: Added `is_quitting` guards to `show_hud` and its timer callback.
18. **UnRAR FFI panic paths (`vendor/unrar/src/open_archive.rs`)**: Replaced `.unwrap()` on `ArchiveFlags::from_bits`, `EntryFlags::from_bits`, and `Code::from` with `from_bits_truncate` / `unwrap_or(Code::Unknown)`, and checked `usize::try_from(p2)` in `Internal::callback`.

---

## 2. Files Modified
- [src/vim.rs](file:///home/sabisho/Projects/yomu/src/vim.rs)
- [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs)
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs)
- [src/app/views/shell.rs](file:///home/sabisho/Projects/yomu/src/app/views/shell.rs)
- [src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)
- [src/app/import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs)
- [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs)
- [src/app/persistence.rs](file:///home/sabisho/Projects/yomu/src/app/persistence.rs)
- [src/app/theme_controller.rs](file:///home/sabisho/Projects/yomu/src/app/theme_controller.rs)
- [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs)
- [src/ui/reader.rs](file:///home/sabisho/Projects/yomu/src/ui/reader.rs)
- [src/ui/reader_state.rs](file:///home/sabisho/Projects/yomu/src/ui/reader_state.rs)
- [src/ui/overlays.rs](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs)
- [src/ui/toolbar.rs](file:///home/sabisho/Projects/yomu/src/ui/toolbar.rs)
- [src/selection.rs](file:///home/sabisho/Projects/yomu/src/selection.rs)
- [src/motion.rs](file:///home/sabisho/Projects/yomu/src/motion.rs)
- [src/pagecache.rs](file:///home/sabisho/Projects/yomu/src/pagecache.rs)
- [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs)
- [vendor/unrar/src/open_archive.rs](file:///home/sabisho/Projects/yomu/vendor/unrar/src/open_archive.rs)

---

## 3. Regression Tests Added
- `selection::tests::toggle_emptying_selection_clears_anchor` ([src/selection.rs](file:///home/sabisho/Projects/yomu/src/selection.rs))
- `vim::tests::ctrl_shift_equals_triggers_zoom_in` ([src/vim.rs](file:///home/sabisho/Projects/yomu/src/vim.rs))
- `pagecache::tests::prefetch_adjust_respects_prefetch_cap_and_eviction_preserves_current` ([src/pagecache.rs](file:///home/sabisho/Projects/yomu/src/pagecache.rs))
- `motion::tests::inertial_scroll_rejects_non_finite_and_kinetic_handles_out_of_order_time` ([src/motion.rs](file:///home/sabisho/Projects/yomu/src/motion.rs))
- `ui::reader_state::tests::continuous_settle_preserves_arrive_until_target_dimensions_known` ([src/ui/reader_state.rs](file:///home/sabisho/Projects/yomu/src/ui/reader_state.rs))
- `tests::phase2_settings_ctrl_comma_no_double_toggle_and_bulk_mark_unread_confirms` ([src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs))

---

## 4. Deferred Issues (Out of Scope for Phase 2)
- **Phase 3 (Native GPUI Kit APIs & Simplification):** Replacing custom `settings_view.rs` / `help_overlay` / `macos_dropdown_button` / manual `actions!` keybindings with native `gpui_kit` components (`Settings`, `Dialog`, `Select`, `Kbd`, `cx.bind_keys`), and deduplicating context-menu/view-adapter boilerplate.
- **Phase 4 (Performance & UI/UX Polish):** Eliminating per-frame `format!` / `PathBuf` allocations in render paths, converting `import_paths` 16 ms polling to async channels, moving startup/theme sync I/O off the UI thread, responsive `MainView::Settings` sizing, and empty-queue / details UX polish.
- **CLI unrecognized flag handling** (`parse_cli_args` in `src/main.rs`): Deferred to avoid altering CLI contract without explicit specification.
