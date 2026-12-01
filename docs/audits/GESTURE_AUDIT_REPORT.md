# Yomu — Gesture Lifecycle, Correctness & Runtime Profiling Audit Report

**Date:** 2026-11-29  
**Scope:** 1:1 Reader Page-Turn Swipes, 1:1 Library Pinch-to-Zoom, Secondary-View Back-Swipe, and Single-Flight Timer Lifecycles.  
**Recommendation:** **CONDITIONAL GO** (All in-repo correctness, lifecycle, and validation gates pass; live Wayland compositor physical trackpad pacing and upstream `gpui-fast-linux` hidden-cursor pinch delivery remain outside automated headless coverage.)

---

## 1. Findings Classified by Severity

### High / Platform-External (Blocked Upstream)
1. **Wayland Pinch Events Dropped When Compositor Auto-Hides Cursor (`gpui-fast-linux 0.1.19`)**
   - **Location:** External dependency `gpui-fast-linux-0.1.19/src/linux/wayland/client.rs` (`wl_pointer::Event::Leave` at L2425–L2441, `Dispatch<ZwpPointerGesturePinchV1>` at L2755–L2757).
   - **Mechanism:** Compositor cursor auto-hide emits `wl_pointer::Event::Leave`, which sets `state.mouse_focused_window = None`. `ZwpPointerGesturePinchV1` returns early when `mouse_focused_window` is `None` (ignoring `keyboard_focused_window` and the `Begin` surface).
   - **Status:** **Not modifiable in Yomu** per `AGENTS.md` Rule 3 (`vendor/` and external GPUI crates are unmodified). Yomu-side `.capture_pinch(...)` and `(0, 0)` anchor fallback are in place so pinch works immediately once `gpui-fast-linux` ships the upstream fix.

### Medium (Fixed in This Audit)
2. **Late `TouchPhase::Ended` with Non-Zero Delta Could Re-Engage Swipe After Timeout Release**
   - **Location:** `src/app/reader_controller.rs` (`on_wheel`), `src/app/views/shell.rs` (`on_scroll`).
   - **Mechanism:** When Wayland stillness release (`40 ms`) already committed or snapped back a swipe (`swipe.is_active() == false`), a late `TouchPhase::Ended` fell through to the `dx.abs() > 0.001` branch and could call `feed_drag` on the release packet itself.
   - **Fix:** Explicitly skip `feed_drag` whenever `touch_phase == TouchPhase::Ended`.

3. **Stale `view_back_swipe` Offset & Modal Precedence in Secondary Views**
   - **Location:** `src/app/views/shell.rs` (`render_two_pane_shell`, `on_scroll`), `src/app/reader_controller.rs` (`open_book`).
   - **Mechanism:** If a user started a `view_back_swipe` and then switched views via sidebar/keybinding or opened a book, `view_back_swipe.offset_x()` could remain non-zero, and `view_back_swipe` was not gated by `overlay.is_none()`.
   - **Fix:** Gated `view_back_swipe` on `this.overlay.is_none()`, ignored `swipe_x` when `!self.can_pop_main_view()`, and reset `view_back_swipe` in `open_book`.

4. **Library Pinch Preset Transition Skipped Cover Cache Invalidation & Missing-Cover Generation**
   - **Location:** `src/main.rs` (`on_library_pinch`).
   - **Mechanism:** Updating `thumbnail_size` directly on `TouchPhase::Ended` bypassed `set_thumbnail_size`, skipping `invalidate_cover_cache_size()` and background cover generation for newly entered size buckets.
   - **Fix:** Route bucket transitions through `self.set_thumbnail_size(new_size, cx)` while preserving continuous `library_pinch_scale`.

### Low (Fixed Previously / Verified)
5. **Consecutive Swipe Lock Delay & Discrete Grid Column Snapping**
   - Verified fixed in `src/motion.rs` (`check_release_timeout` clears `locked` after `SWIPE_RELEASE_TIMEOUT = 40 ms`; `locked_at` prevents blocked events from refreshing `SWIPE_GESTURE_TIMEOUT`) and `src/ui/components.rs` (`compute_responsive_grid_scaled` scales `card_w` 1:1 when `scale != 1.0`).

---

## 2. Timer Lifecycle Analysis

All three single-flight timer loops share the same structural invariants:

| Timer Loop | Guard Flag | Wakeup Interval | Shutdown / View-Close Safety | Stale-Event Handling |
|---|---|---|---|---|
| `schedule_reader_swipe_release_check` (`src/app/reader_controller.rs`) | `reader_swipe_timer_active` | `SWIPE_RELEASE_TIMEOUT` (`40 ms`) | Clears flag on `is_quitting`, `reader.is_none()`, or `this.update` error | Checks `reader.swipe.remaining_release_timeout(now)`; sleeps remaining delta in same loop if newer `Moved` arrived |
| `schedule_reader_stillness_check` (`src/app/reader_controller.rs`) | `reader_stillness_timer_active` | `INERTIA_STILLNESS_THRESHOLD` (`35 ms`) | Clears flag on `is_quitting`, `reader.is_none()`, or `this.update` error | Checks `reader.kinetic.remaining_stillness_timeout(now)`; avoids double-trigger if `advance_animations` already started inertia |
| `schedule_view_back_swipe_release_check` (`src/app/views/shell.rs`) | `view_back_swipe_timer_active` | `SWIPE_RELEASE_TIMEOUT` (`40 ms`) | Clears flag on `is_quitting` or `this.update` error | Checks `view_back_swipe.remaining_release_timeout(now)`; exits cleanly when `can_pop_main_view()` is false |

- **No leaked/infinite timers:** Every early return clears the `*_timer_active` flag before exiting the loop, and `this.update(cx, ...)` returning `Err` (entity dropped on shutdown) breaks out of the loop immediately.
- **No lost wakeups:** If a newer `Moved` event arrives while the timer is sleeping, `remaining_*_timeout(now)` returns `Some(rem > 0)` and the loop sleeps `rem` before re-checking, guaranteeing eventual settlement.
- **Single-settlement guarantee:** `HorizontalSwipe::release` immediately sets `active = false` and clears `last_event`, so neither a late `TouchPhase::Ended` nor a subsequent timer wakeup can settle the same gesture twice.

---

## 3. Gesture State Machine & Reader Interaction Verification

- **State Transitions Verified (Source + Headless Tests):**
  - `Begin → Drag → Release → Commit`: Continues smoothly via `PageTransition::from_drag(travel, start_shift)` from the exact live `offset_x / vp.width` drag position.
  - `Begin → Drag → Release → SnapBack`: Exponentially settles `offset_x` to `0.0` via `step_settle(dt)` (`SWIPE_SETTLE_TAU_SECS = 0.045 s`); a new swipe during snap-back catches `offset_x` mid-flight cleanly.
  - `Boundary Rubber-Banding`: `0.25x` damped travel capped at `±0.22 * vp.width` with guaranteed `SnapBack` when no neighbor exists.
  - `LTR / RTL & Single / Double Spreads`: `Reader::neighbor_page` and `Reader::can_swipe_directions` respect `SpreadPlan` and `ReadingDirection`; `src/ui/reader.rs` renders both active and adjacent spreads live.
  - `Zoomed Panning vs. Page-Turn`: `can_pan_x && !reader.swipe.is_active()` pans 1:1 first and locks (`mark_locked`) so hitting the horizontal pan edge mid-swipe does not flip the page; active horizontal swipes suppress vertical `dy` scroll/kinetic wobble.
  - `Keyboard & Discrete Wheel`: Unchanged; `discrete` (`ScrollDelta::Lines`) continues to turn immediately without entering 1:1 drag state.

---

## 4. Runtime Performance & Optimization Assessment

- **Timer Task Reduction (Source-Level):** Single-flight loops reduce background task spawns from ~1 per `Moved` packet (~70+ tasks per 300 ms gesture at 240 Hz) to **1** task per gesture.
- **`sync_reader` Tier Gating (Source-Level):** `ReaderSyncKey` tracks `zoom_tier: u32` (`layout::tier_for(...)`) rather than raw `zoom_bits`, allowing continuous 60/120/240 Hz pinch frames to hit the `last_sync_key` fast path with zero eviction/prefetch work between decode-tier crossings.
- **Clamped No-Op Suppression (Source-Level):** `HorizontalSwipe::feed_drag` returns `false` when clamped `offset_x` is unchanged, avoiding redundant `cx.notify()` redraws.
- **Limitation:** Physical Wayland compositor frame-pacing measurements (60/120/240 Hz hardware timings) were **not** instrumented or measured in this headless environment.

---

## 5. Validation Results

All validation commands ran inside `devenv shell` after final edits and exited with code `0`:

| Command | Outcome | Details |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | **PASS** | Exit code 0 |
| `devenv shell cargo check --all-targets` | **PASS** | Exit code 0 |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS** | Exit code 0, 0 warnings |
| `devenv shell cargo test --all-targets` | **PASS** | `src/lib.rs`: **210 passed**, 0 failed, 2 ignored (`8.34s`); `src/main.rs`: **275 passed**, 0 failed, 16 ignored (`12.34s`) |

**Added / Updated Regression Tests:**
- `motion::tests::horizontal_swipe_1to1_drag_commit_snap_back_and_lock` ([src/motion.rs](file:///home/sabisho/Projects/yomu/src/motion.rs))
- `motion::tests::page_transition_from_drag_continues_seamlessly` ([src/motion.rs](file:///home/sabisho/Projects/yomu/src/motion.rs))
- `app::reader_controller::tests::test_trackpad_horizontal_swipe_navigation_and_panning` ([src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)) — includes late `TouchPhase::Ended` non-zero delta regression check
- `tests::library_pinch_adjusts_thumbnail_size` ([src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs))

---

## 6. Remaining Risks & Final Recommendation

- **Remaining Risks:**
  1. Physical trackpad feel, Wayland `zwp_pointer_gesture_pinch_v1` delivery while cursor is hidden (blocked upstream in `gpui-fast-linux 0.1.19`), and 120/240 Hz real compositor frame pacing are **UNVERIFIED** by headless `TestAppContext` tests.
- **Recommendation:** **CONDITIONAL GO** — safe to ship the in-repo gesture & timer lifecycle changes; verify physical Wayland trackpad feel manually, and track the upstream `gpui-fast-linux` `wl_pointer::leave` pinch fix separately.
