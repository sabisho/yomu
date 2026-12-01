# Phase 3 — Application Orchestration, Autosave & State Integrity Implementation Report

**Date:** 2026-11-29  
**Scope:** Autosave debounce & persistence efficiency, modal & keyboard routing precedence, dialog-stack synchronization, quit preservation, `clear_all_data` reset completeness, and concurrent import feedback.  
**Baseline (post-Phase 2):** 479 active tests passing (207 lib + 272 bin; 18 ignored).

---

## 1. Verified Findings & Root Causes

### Persistence & Autosave (`src/app/persistence.rs`, `src/progress.rs`)

1. **Autosave debounce timer race & unreachable `AUTOSAVE_MAX_DELAY` — Confirmed & Fixed**
   - **Root Cause:** `save_progress_debounced` and `save_library_debounced` only spawned a single 500ms timer when `*_save_pending` was `false`, never resetting on subsequent calls (acting as a fixed throttle, making `AUTOSAVE_MAX_DELAY` unreachable) and lacking a generation token—so an immediate `save_*` followed by a new `save_*_debounced` could be prematurely flushed by the stale earlier timer.
   - **Fix:** Captured `scheduled_seq = self.progress_seq` / `self.save_seq` per timer and rescheduled on every debounced call. Timers now flush only when `!this.is_quitting && this.*_save_pending && this.*_seq == scheduled_seq`, invalidating stale timers across both repeated debounced updates and interleaved immediate saves while making `AUTOSAVE_MAX_DELAY` reachable.

2. **Unnecessary progress harvesting & writes on library-only mutations — Confirmed & Fixed**
   - **Root Cause:** `ProgressStore::harvest_from_library` unconditionally cloned `book.id` and bumped `mutation_seq` for every active book even when unchanged, and never removed entries for books whose progress was reset. `save_library` and `save_library_debounced` unconditionally called `save_progress` / `save_progress_debounced`.
   - **Fix:** `harvest_from_library` now only updates/inserts when `BookProgress` differs, removes entries for reset books, and bumps `mutation_seq` only on actual changes. `save_library` and `save_library_debounced` only trigger `save_progress` / `save_progress_debounced` when `progress.mutation_seq()` actually changed.

3. **Unnecessary full `Library`/`ProgressStore` clones during `request_quit` — Confirmed & Fixed**
   - **Root Cause:** `request_quit` cloned `self.library` and `self.progress` unconditionally even when `target_seq <= last_saved_seq` or `mutation_seq <= last_saved_mutation_seq`.
   - **Fix:** Only clone `self.library` and `self.progress` in `request_quit` when a dirty write is actually needed (`Option<Library>` / `Option<ProgressStore>`).

---

### Modal & Keyboard Correctness (`src/main.rs`, `src/app/keybindings.rs`, `src/app/actions.rs`, `src/app/state.rs`, `src/ui/overlays.rs`)

4. **Modal precedence for `OpenSettings`, `ToggleSidebar`, and `ToggleFullscreen` — Confirmed & Fixed**
   - **Root Cause:** `open_settings_window`/`open_settings`, `toggle_sidebar`, and `ToggleFullscreen` did not check `self.overlay.is_some()` (or `self.reader.is_some()` for sidebar), allowing `ctrl-,` to overwrite active `Confirm`/`Series`/`Properties` modals and `ctrl-b` to toggle the sidebar behind modals or in reader mode.
   - **Fix:** Guarded `open_settings_window`/`open_settings` when a non-Settings overlay is open (and when `is_quitting`), guarded `ToggleFullscreen` with `this.overlay.is_none()`, and guarded `toggle_sidebar` with `self.is_quitting || self.overlay.is_some() || self.reader.is_some()`.

5. **Dialog-stack desynchronization in `confirm_accept` & repeated `ConfirmAction` predicate — Confirmed & Fixed**
   - **Root Cause:** `confirm_accept` checked `window.has_active_dialog(cx)` before `window.close_dialog(cx)` had closed the alert dialog, causing `confirm_accept` on a standalone `Confirm(ResetSettings)` (with no Settings dialog underneath) to trap `self.overlay` in `Some(Overlay::Settings)`. Additionally, the settings-return `ConfirmAction` match was duplicated in 4 places.
   - **Fix:** Added `ConfirmAction::returns_to_settings(&self) -> bool` on `ConfirmAction` and tracked `confirm_return_to_settings: bool` on `Yomu` from `open_confirm_alert`/`prompt_confirm` through `confirm_accept`, `close_overlay_window`/`close_overlay`, and `on_cancel`. Also closed the alert dialog before `confirm_accept` in `on_overlay_key`.

6. **Library-only shortcuts active outside `MainView::AllManga` — Confirmed & Fixed**
   - **Root Cause:** `on_library_key` only checked `is_library_view` for search, allowing `C-a`, `x`, `escape`/`backspace`, and `delete` to mutate `AllManga` selection/books while on `ContinueReading` or `Details`.
   - **Fix:** Returned early in `on_library_key` when `!is_library_view` (clearing `self.search_active = false`).

7. **Context-menu selection clearing missing `cx.notify()` — Confirmed & Fixed**
   - **Fix:** Passed `cx: &mut Context<Self>` to `build_book_context_menu` and `build_group_context_menu` and called `cx.notify()` whenever a non-empty `self.selection` is cleared.

---

### Application-State Consistency (`src/app/import.rs`, `src/app/persistence.rs`)

8. **Failed quit destroyed open reader state — Confirmed & Fixed**
   - **Root Cause:** `request_quit` called `self.cleanup_current_reader()` before the background save succeeded, so cancelling `ForceQuit` after a save failure left the user out of their open book.
   - **Fix:** Deferred `this.cleanup_current_reader()`, `this.overlay = None`, and `this.toast = None` until `Ok(())` right before `cx.quit()`.

9. **`clear_all_data` left stale UI & navigation state — Confirmed & Fixed**
   - **Fix:** `clear_all_data` now resets `view_mode_grid`, reapplies the default theme (`self.apply_theme`), clears `search_query`, `search_active`, and `search_input`, resets `selected_book_id`, `active_section`, `active_view` (`AllManga`), and `nav_history` (`[AllManga]`, `nav_history_idx = 0`).

10. **Concurrent drag-and-drop import silently ignored — Confirmed & Fixed**
    - **Fix:** `import_paths` now shows `"An import is already in progress"` via `self.show_toast` when `self.importing` is `true`.

---

## 2. Files Modified

- `src/progress.rs`
- `src/app/persistence.rs`
- `src/app/state.rs`
- `src/app/actions.rs`
- `src/app/keybindings.rs`
- `src/app/import.rs`
- `src/app/views/details.rs`
- `src/app/views/continue_reading.rs`
- `src/app/views/library.rs`
- `src/ui/overlays.rs`
- `src/main.rs`
- `src/tests.rs`

---

## 3. Regression Tests Added

- `tests::test_phase3_autosave_debounce_max_delay_and_library_only_mutations` (deterministic `cx.executor().advance_clock(...)` tests for true debounce, stale timer invalidation after immediate save, `AUTOSAVE_MAX_DELAY`, and library-only mutations not dirtying `ProgressStore`)
- `tests::test_phase3_modal_precedence_shortcuts_clear_all_and_quit_preservation` (shortcuts outside `AllManga`, modal precedence for `OpenSettings`/`ToggleSidebar`, `confirm_accept` without underlying Settings dialog, `clear_all_data` full UI/nav reset, concurrent import toast, and failed quit preserving open `Reader`)

---

## 4. Validation Results (`devenv shell`)

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **481 active tests passed**, 0 failed (lib: 207 passed, 2 ignored; bin: 274 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly (`1m 07s`) |

**Wayland Live Testing:** Not performed in this headless CLI session (**UNVERIFIED**).
