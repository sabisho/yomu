# Phase 1 Implementation Report — Critical Correctness & State Reliability

**Date:** 2026-11-25  
**Scope:** Phase 1 of the full-codebase audit — correctness, application state, concurrency, resource safety, archive security, and user-facing bugs.

---

## 1. Verified Findings

All Phase 1 audit findings listed below were verified against the current source prior to editing:

1. **Invisible Application Toasts (`src/main.rs`, `src/app/state.rs`):** `Yomu::show_toast` and startup recovery in `Yomu::with_dirs` wrote `self.toast`, but no render method displayed it.
2. **Keyboard Confirm Left `AlertDialog` Open (`src/app/keybindings.rs`, `src/app/actions.rs`):** Pressing `enter` or `y` in `on_overlay_key` invoked `confirm_accept` without closing the underlying `gpui_kit` `AlertDialog` (`window.close_dialog(cx)`).
3. **`back_to_settings` Overlay/Dialog Desynchronization (`src/main.rs`, `src/app/actions.rs`, `src/app/keybindings.rs`):** `back_to_settings` unconditionally set `self.overlay = Some(Overlay::Settings)` without verifying whether a `Settings` dialog was actually open underneath, and `on_overlay_key` called `close_overlay` instead of `close_overlay_window`.
4. **Settings Dialog Focus Stealing (`src/main.rs`):** `show_settings_dialog_on_window` called `window.focus(&focus, cx)` unconditionally inside the `window.open_dialog` render closure on every frame.
5. **Search Deactivation Focus Loss (`src/app/state.rs`, `src/app/keybindings.rs`, `src/main.rs`):** `deactivate_search` cleared `search_active` without restoring focus to `self.focus_handle`.
6. **Stale Probe Completion Race (`src/app/reader_controller.rs`):** `pages_probed` checked only `reader.book_id != book_id`, lacking `Arc::ptr_eq` cancellation-token identity validation.
7. **Outgoing Transition Texture Premature Drop (`src/app/reader_controller.rs`):** `page_decoded` pushed replaced `old.image` textures to `self.garbage` without checking `reader.outgoing`.
8. **Premature `opened`/`last_read` Mutation in `open_book` (`src/app/reader_controller.rs`):** `open_book` marked the book as `opened = true` and updated `last_read` before the background existence check completed.
9. **Continuous-Mode Failed Page Overlay (`src/ui/reader.rs`):** A single failed page in continuous mode pushed a `size_full()` centered `reader_error`, covering all other visible pages.
10. **Stale/Broken Handle Retention in `ARCHIVE_POOL` (`src/archive.rs`):** `ARCHIVE_POOL` keyed `ZipArchive` handles only by `PathBuf` without checking file length or mtime, and returned handles to the pool even on read/probe errors.
11. **`Library::remove` Favorite Leak (`src/library.rs`):** `Library::remove` did not remove the book's ID from `self.favorites`, allowing deterministic re-imports to silently resurrect stale favorite status.
12. **`DecodeAdmissionController` Race & Unchecked `adjust` (`src/pagecache.rs`, `src/app/reader_controller.rs`):** `try_admit_prefetch` incremented `active_total_count` before verifying `prefetch_cap`; `DecodeReservation::adjust` incremented `active_bytes` without checking `budget` or `MAX_SAFE_PAGE_DECODE_BYTES`; `plan_eviction` used `current + KEEP_AHEAD` (debug overflow risk near `usize::MAX`).
13. **Non-Finite Value Handling (`src/layout.rs`, `src/motion.rs`):** `clamp_zoom`, `classify_image_aspect_ratio`, `smooth_toward`, and `step_scroll` propagated `NaN`/`Infinity`.
14. **Folder Containment & ZIP Probe Entry Validation (`src/archive.rs`):** `resolve_safe_folder_entry` silently skipped containment if `canonicalize()` failed (e.g., broken symlinks), and the ZIP loop in `probe_pages_dimensions` omitted `is_safe_archive_entry_name`.

---

## 2. Findings Already Fixed or False Positives

- **Core ZIP/RAR `is_safe_archive_entry_name` & Bounded Extraction:** Already implemented and effective in `archive::read_zip_page`, `archive::list_zip_pages`, `archive::list_rar_pages`, `archive::probe_page_dimensions` (single-page), and `unrar`'s `read_bounded(MAX_PAGE_BYTES)`. Only the batch ZIP loop in `probe_pages_dimensions` and `canonicalize()` error handling in `resolve_safe_folder_entry` required hardening.
- **`sync_reader` Outgoing Texture Protection:** `sync_reader` eviction already checked `reader.outgoing` via `Arc::ptr_eq`; only `page_decoded` was missing the same guard.
- **UI-Thread Synchronous I/O:** No blocking I/O was added; `ARCHIVE_POOL` metadata checks run strictly on background executors.

---

## 3. Root Cause & Implementation Details

### Files Modified
- [`src/main.rs`](../../src/main.rs):
  - `show_toast` now dispatches a native `gpui_kit` notification via `window.push_notification(msg, cx)` when `Root` is mounted (`matches!(window.root::<gpui_kit::component::Root>(), Some(Some(_)))`), while retaining `self.toast` + 5s timer for state/test parity.
  - Added `pending_startup_toast` flush in `Yomu::render` when `Root` is mounted.
  - Guarded `show_settings_dialog_on_window` initial focus with `Cell::new(true)` so subsequent frames do not steal focus.
  - Updated `close_overlay_window` to check `window.has_active_dialog(cx)` after `window.close_dialog(cx)` before restoring `Overlay::Settings` (and restoring `window.focus(&self.focus_handle, cx)`).
  - Updated `on_mouse_down` to call `this.deactivate_search(window, cx)`.
- [`src/app/state.rs`](../../src/app/state.rs):
  - Added `pending_startup_toast: Option<SharedString>` to `Yomu`.
  - Updated `deactivate_search(&mut self, window: &mut Window, cx: &mut Context<Self>)` to restore `window.focus(&self.focus_handle, cx)`, and added `deactivate_search_without_window` for `InputEvent::PressEnter`.
- [`src/app/keybindings.rs`](../../src/app/keybindings.rs):
  - Imported `gpui_kit::component::WindowExt as _`.
  - Updated `on_overlay_key` `"enter" | "y"` to call `window.close_dialog(cx)` after `self.confirm_accept(window, cx)` (except `ForceQuit`).
  - Routed overlay Escape/Cancel keys through `self.close_overlay_window(window, cx)`.
- [`src/app/actions.rs`](../../src/app/actions.rs):
  - Tracked `was_in_settings` when opening `ConfirmDialog` (`open_confirm_alert` / `prompt_confirm`) and checked `window.has_active_dialog(cx)` in `confirm_accept`, restoring `self.focus_handle` when returning to Settings.
- [`src/app/reader_controller.rs`](../../src/app/reader_controller.rs):
  - Moved `opened = true` / `last_read` progress updates from `open_book` into `pages_listed` (`Ok(pages)`).
  - Passed `cancel: Arc<AtomicBool>` to `pages_probed` and validated `Arc::ptr_eq` before mutating `Reader`.
  - Checked `reader.outgoing` before queueing replaced `old.image` textures to `self.garbage` in `page_decoded`.
  - Checked `if !reservation.adjust(exact_estimate)` in `request_page`.
- [`src/ui/reader.rs`](../../src/ui/reader.rs):
  - Added `reader_page_error` positioned at `(left, top - reader.off.1, width, height)` for per-page decode errors in continuous mode.
- [`src/archive.rs`](../../src/archive.rs):
  - Added `(len, modified)` metadata validation to `CachedArchive` / `checkout_archive` / `checkin_archive`, and skipped `checkin_archive` on error in `read_zip_page` and `probe_page_dimensions`.
  - Updated `resolve_safe_folder_entry` to propagate `canonicalize()` errors instead of skipping containment.
  - Added `is_safe_archive_entry_name(name)` check in `probe_pages_dimensions` ZIP loop.
- [`src/library.rs`](../../src/library.rs):
  - Added `self.favorites.remove(id)` in `Library::remove`.
- [`src/pagecache.rs`](../../src/pagecache.rs):
  - Reordered `try_admit_prefetch` to reserve `active_bytes` before incrementing `active_total_count`.
  - Updated `DecodeReservation::adjust(&mut self, new_bytes: u64) -> bool` to enforce `budget` / `MAX_SAFE_PAGE_DECODE_BYTES` via CAS loop.
  - Used `current.saturating_add(KEEP_AHEAD)` in `plan_eviction`.
- [`src/layout.rs`](../../src/layout.rs) & [`src/motion.rs`](../../src/motion.rs):
  - Added `is_finite()` guards to `clamp_zoom`, `classify_image_aspect_ratio`, `smooth_toward`, and `step_scroll`.

---

## 4. Regression Tests Added

- [`src/library.rs`](../../src/library.rs): `removing_favorited_book_clears_favorite_for_reimport`
- [`src/layout.rs`](../../src/layout.rs): `non_finite_zoom_and_threshold_are_handled_safely`
- [`src/motion.rs`](../../src/motion.rs): `non_finite_scroll_inputs_terminate_cleanly`
- [`src/pagecache.rs`](../../src/pagecache.rs): `reservation_adjust_enforces_budget_and_eviction_avoids_overflow`
- [`src/archive.rs`](../../src/archive.rs): `folder_containment_rejects_escaping_and_broken_symlinks_and_zip_probe_skips_unsafe_names`
- [`src/tests.rs`](../../src/tests.rs):
  - `phase1_confirm_dialog_keyboard_accept_and_cancel_close_gpui_dialog`
  - `phase1_settings_focus_not_stolen_and_search_restores_focus`
  - `phase1_reader_probe_token_and_failed_open_book_and_outgoing_texture_safety`

---

## 5. Exact Validation Results

Executed inside `devenv shell`:
- `devenv shell cargo fmt --all -- --check` — **exit code 0**
- `devenv shell cargo check --all-targets` — **exit code 0**
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `devenv shell cargo test --all-targets` — **exit code 0**
  - `yomu` lib unit tests: **188 passed, 0 failed, 2 ignored**
  - `yomu` bin UI/integration tests: **253 passed, 0 failed, 16 ignored**
  - **Total:** **441 active tests passing**, 0 failed, 18 ignored benchmarks.

---

## 6. Remaining Limitations & Manual Testing Requirements

- **Wayland Compositor Visual Verification: UNVERIFIED** — Headless `TestAppContext` tests verify dialog state, focus transitions, notification dispatch, and continuous-mode error bounds, but interactive Wayland rendering of `gpui_kit` `Notification` stacking/placement, `AlertDialog` visual dismissal, and continuous-mode per-page error card styling must be verified manually in a live Wayland session.
