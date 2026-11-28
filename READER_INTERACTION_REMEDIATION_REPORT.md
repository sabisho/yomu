# Yomu Reader Interaction Remediation Report

## 1. Original Issue

Horizontal two-finger trackpad swiping in normal (non-continuous, non-webcomics) reader mode did not turn pages. Additional audit findings covered overlay pointer/scroll isolation, same-page `goto_page` arrival handling, Vim boundary scroll counts, continuous-mode lateral clicks, non-Vim keyboard consistency, and unnecessary kinetic/pinch overhead.

---

## 2. Root Cause

1. **Trackpad horizontal swipe navigation (`src/app/reader_controller.rs`, `src/main.rs`):**
   - `on_scroll` sets `discrete = matches!(event.delta, ScrollDelta::Lines(_))`. Trackpad gestures emit `ScrollDelta::Pixels(delta)`, so `discrete` is `false`.
   - `Yomu::on_wheel` only used `dx` when `max.0 > EDGE_EPS` (horizontal panning) and never triggered `turn_by` on horizontal deltas—either when `max.0 <= EDGE_EPS` or at horizontal pan boundaries.
   - Discrete horizontal wheel events (`Shift+Wheel` / tilt wheel) were likewise ignored for page turning.
   - On Linux Wayland/X11 (`gpui-fast-linux` 0.1.13), `ScrollEvent.touch_phase` is always `TouchPhase::Moved` without `Started`/`Ended` events, whereas macOS emits `Started`/`Moved`/`Ended` plus post-`Ended` momentum events.

2. **Overlay & Navigation Correctness:**
   - `help_overlay` (`src/ui/overlays.rs`) lacked `.occlude()` and mouse/scroll propagation stoppers, allowing clicks and wheel events to reach the reader behind it.
   - `Yomu::goto_page` (`src/app/reader_controller.rs`) returned early when `target == reader.page` without applying `Arrive` (preventing `gg`/`Home`/`1G` from scrolling back to the top of the current page).
   - `Yomu::scroll` (`src/app/reader_controller.rs`) hardcoded `1` instead of `count` when turning pages at scroll boundaries.
   - `Yomu::drag_end` (`src/app/reader_controller.rs`) left lateral click-to-turn zones active in `continuous` / `webcomics` mode even though lateral chevrons were hidden.

3. **Non-Vim Keyboard Consistency (`src/app/keybindings.rs`):**
   - `"C-minus"` and `"C-plus"` did not match `vim::key_token()` output (`"C--"` and `"C-+"`).
   - `"f"` cycled fit mode instead of toggling fullscreen, while `"tab"` was unbound despite the `"Fit mode (Tab)"` tooltip.
   - `"left"` and `"right"` turned pages immediately instead of panning horizontally first when zoomed in.

4. **Performance Cleanup (`src/app/reader_controller.rs`):**
   - `on_wheel` pushed kinetic motion and scheduled stillness timers even when the page could not scroll (`max.0 <= EDGE_EPS && max.1 <= EDGE_EPS`).
   - `on_pinch` called `show_hud` (spawning a new 2s timer) and `save_library_debounced` on every pinch `Moved` frame.

---

## 3. Implemented Solution

- **Phase 1 (`src/motion.rs`, `src/ui/reader_state.rs`, `src/app/reader_controller.rs`):**
  - Added `motion::HorizontalSwipe` with `SWIPE_TURN_THRESHOLD` (`40.0` px) and `SWIPE_GESTURE_TIMEOUT` (`150` ms) to accumulate predominantly horizontal deltas (`|dx| > |dy|`), reset on `TouchPhase::Started`, `Cancelled`, axis reversal, or inactivity timeout, and lock after a turn (including across `TouchPhase::Ended` so macOS momentum events cannot double-turn).
  - Updated `Yomu::on_wheel` to respect LTR/RTL reading direction, prioritize horizontal panning when zoomed in (`max.0 > EDGE_EPS`) before turning at the boundary (and locking the current pan gesture so hitting the wall mid-pan does not immediately flip), handle discrete horizontal wheel input, and preserve natural scrolling in `continuous` / `webcomics` mode.
- **Phase 2 (`src/ui/overlays.rs`, `src/app/reader_controller.rs`):**
  - Added `.id(...)`, `.occlude()`, and `stop_propagation()` handlers for mouse down/up, click, and scroll on the `help_overlay` scrim.
  - Updated `goto_page` to apply `reader.arrive = Some(arrive)` and `cx.notify()` when `target == reader.page`.
  - Updated `scroll()` to pass `count` to `turn_by` at scroll boundaries.
  - Guarded lateral click-to-turn zones in `drag_end` with `if !reader.continuous`.
- **Phase 3 (`src/app/keybindings.rs`):**
  - Fixed zoom tokens to `"+" | "=" | "C-=" | "C-+" | "C-S-="` and `"-" | "C--"`.
  - Bound `"tab"` to fit-mode cycling and `"f"` to `window.toggle_fullscreen()`.
  - Routed `"left"` / `"right"` through `self.scroll(Dir::Left/Right, Amount::Line, 1, vp, cx)` for zoom-aware panning and RTL-aware page turning.
- **Phase 4 (`src/app/reader_controller.rs`):**
  - Gated `kinetic.push_motion`, `kinetic.end_touch`, and `schedule_reader_stillness_check` on `can_scroll_x || can_scroll_y`.
  - Split `zoom_to_inner(..., commit, cx)` so `on_pinch` updates zoom and HUD text smoothly during `TouchPhase::Moved` without spawning timers or debounced saves per frame, committing `show_hud` and `save_library_debounced` once on `TouchPhase::Ended`.

---

## 4. Files Modified

- `src/motion.rs`
- `src/ui/reader_state.rs`
- `src/ui/overlays.rs`
- `src/app/reader_controller.rs`
- `src/app/keybindings.rs`
- `READER_INTERACTION_REMEDIATION_REPORT.md` (new report)

---

## 5. Tests Added

- `src/motion.rs`:
  - `motion::tests::horizontal_swipe_accumulates_locks_and_resets_across_platforms`
- `src/app/reader_controller.rs`:
  - `app::reader_controller::tests::test_trackpad_horizontal_swipe_navigation_and_panning`
  - `app::reader_controller::tests::test_goto_same_page_scroll_count_and_pinch_persistence`
- `src/app/keybindings.rs`:
  - `app::keybindings::tests::test_non_vim_keyboard_consistency_and_zoomed_arrow_panning`
  - `app::keybindings::tests::test_help_overlay_blocks_pointer_and_scroll_events_on_reader`

---

## 6. Commands Executed and Results

All validation commands were executed inside `devenv shell` after the final code edit and exited with code `0`:

| Command | Result |
| --- | --- |
| `devenv shell cargo fmt --all -- --check` | Passed (exit code `0`) |
| `devenv shell cargo check --all-targets` | Passed (exit code `0`) |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | Passed (exit code `0`) |
| `devenv shell cargo test --all-targets` | Passed: **198 passed, 0 failed, 2 ignored** (lib); **266 passed, 0 failed, 16 ignored** (bin) — **464 active tests passing** |

---

## 7. Platform-Specific Considerations & Remaining Limitations

- **Wayland / X11 (`gpui-fast-linux`):** `ScrollEvent.touch_phase` is always `TouchPhase::Moved` (never `Started`/`Ended`), so consecutive swipe separation relies on the 150 ms `SWIPE_GESTURE_TIMEOUT` inactivity fallback.
- **macOS & Windows:** Momentum-phase protection and `TouchPhase::Ended` locking are verified via unit and `TestAppContext` simulations; live compositor/hardware trackpad behavior on Wayland, macOS, and Windows is **UNVERIFIED** in this headless test environment.
- **Pinch-to-zoom without `TouchPhase::Ended`:** If a platform or window focus change drops `TouchPhase::Ended` mid-pinch, `self.hud` remains visible until the next HUD event or reader close, and `save_library_debounced` is not triggered until the next library save/shutdown (though `library.settings_mut().zoom` is updated).

---

## 8. Recommendations for Future Improvements

- Verify live Wayland/macOS trackpad swipe feel and tune `SWIPE_TURN_THRESHOLD` (`40.0` px) if needed on high-DPI trackpads.
- Consider adding a short fallback timer on `on_pinch` `Moved` if any platform is observed omitting `TouchPhase::Ended` for pinch gestures.
