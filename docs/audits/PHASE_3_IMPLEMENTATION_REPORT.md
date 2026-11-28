# Phase 3 Implementation Report — Animation, Motion & Kinetic Scrolling

**Date:** 2026-11-25  
**Scope:** Phase 3 of the full-codebase audit — frame-timing consistency, first-frame clock initialization, horizontal & vertical kinetic scrolling, eliminating idle animation-frame spinning, respecting `settings.animate`, and subtle transition polish.

---

## 1. Official GPUI & GPUI Kit APIs Investigated

Inspected `gpui-kit = 0.9.0`, `gpui-base = 0.9.0`, `vendor/gpui-component`, and `gpui-fast = 0.1.13`:

- **Touchpad Momentum (`ScrollEvent` / `ScrollDelta::Pixels`):** `gpui-fast 0.1.13` implements `TouchGestureRecognizer` (`has_momentum()`, `tick_momentum()`) for touchscreen flings, and `gpui-base 0.9.0` `ScrollBounce` handles overscroll rubber-banding. However, neither GPUI's Linux (Wayland/X11) nor Windows pointer/scroll backends synthesize post-lift trackpad inertial `ScrollEvent`s.
- **macOS Native Momentum:** AppKit / GPUI's macOS backend dispatches native inertial `ScrollEvent`s (`TouchPhase::Moved` / `TouchPhase::Ended`), so `PlatformScrollController::has_native_momentum()` remains `true` on `cfg!(target_os = "macos")` as a pure pass-through.
- **Conclusion:** Retaining `PlatformScrollController` as a minimal, isolated Linux/Windows fallback for trackpad `ScrollDelta::Pixels` remains necessary until upstream GPUI adds cross-platform trackpad momentum.
- **Transitions:** `gpui_kit::base::animation::EffectTransition` with `ease_out_cubic` is used for declarative element transitions.

---

## 2. Verified Motion Audit Findings

1. **Dual Frame Clocks (`src/main.rs`, `src/ui/scroll.rs`):** `PlatformScrollController::step` ignored `Yomu::frame_delta(now)`'s VSync low-pass filter and computed its own raw `now.duration_since(last)`.
2. **First-Frame Input Latency Bias (`src/main.rs`):** `Yomu::wake()` set `self.last_frame = Some(Instant::now())` on input, causing the first rendered frame to measure input-to-render latency and seed `dt_smoothed` too low.
3. **Dropped Horizontal Inertia (`src/ui/scroll.rs`):** `PlatformScrollController::step` ignored `_dx` from `self.kinetic.step(dt)` and only updated `offset.y`.
4. **Idle `request_animation_frame()` Spinning (`src/ui/scroll.rs`, `src/main.rs`, `src/ui/reader.rs`):** `handle_wheel` returned `true` on `TouchPhase::Moved` and both `Yomu::render` and `Reader::advance_animations` kept `request_animation_frame()` spinning while `is_awaiting_release()` was true.
5. **No-Op Wheel Wakeups (`src/ui/scroll.rs`):** Zero or non-finite wheel deltas still returned `true` and woke the frame loop.
6. **Non-Deterministic `Instant::now()` in `KineticScroll::end_touch` (`src/motion.rs`):** `end_touch` read wall-clock `Instant::now()` instead of accepting `now: Instant`.
7. **`Reader::animate` Overwritten (`src/app/reader_controller.rs`):** `sync_reader` unconditionally set `reader.animate = true;` on every frame, nullifying `settings.animate`.
8. **Transition Key & Scrim Consistency (`src/app/views/shell.rs`, `src/ui/overlays.rs`, `src/ui/reader.rs`):** `MainView::Details(_)` and `AllManga` group switches shared static transition keys; `help_overlay` scrim snapped while the panel faded; reader HUD pills snapped on mount.

---

## 3. Implementation Details

### Frame Timing (`src/main.rs`, `src/motion.rs`)
- Removed `Yomu::wake()` so input events never seed `last_frame`.
- Updated `Yomu::frame_delta(now)` to return `motion::DEFAULT_FRAME_DT` (`0.016`) on the first animated frame (`last_frame == None`) without seeding `dt_smoothed`, and to reset `dt_smoothed` and cap at `motion::MAX_FRAME_SECS` (`0.05`) on gaps `> 0.25s`.
- Removed `PlatformScrollController::last_frame_time` and changed `PlatformScrollController::step(&mut self, dt: f32, scroll_handle: &ScrollHandle)` to consume the same smoothed `dt` from `Yomu::frame_delta(now)`.

### Kinetic Scrolling & Idle Scheduling (`src/ui/scroll.rs`, `src/motion.rs`, `src/app/views/shell.rs`, `src/app/reader_controller.rs`, `src/ui/reader.rs`, `src/app/state.rs`)
- **Horizontal & Diagonal Inertia:** `PlatformScrollController::step` now updates both `offset.x` and `offset.y` against `scroll_handle.max_offset()`, clamping velocity independently per axis via `kinetic.clamp_velocity(hit_x, hit_y)`.
- **Zero Idle Spinning:** `handle_wheel` returns `false` on `TouchPhase::Moved` and on zero/non-finite deltas. Instead of spinning `request_animation_frame()` while `is_awaiting_release()`, `shell.rs` (`schedule_library_stillness_check`) and `reader_controller.rs` (`schedule_reader_stillness_check`) spawn a single coalesced 35 ms (`INERTIA_STILLNESS_THRESHOLD`) timer keyed by `library_stillness_seq` / `reader_stillness_seq`.
- **Deterministic Time Injection:** Updated `KineticScroll::end_touch(&mut self, now: Instant, allow_inertia: bool)` and added non-finite guards to `KineticScroll::push_motion`.

### Animation Settings & Transitions (`src/app/reader_controller.rs`, `src/app/views/shell.rs`, `src/ui/overlays.rs`, `src/ui/reader.rs`)
- Replaced `reader.animate = true;` in `sync_reader` with `reader.animate = self.library.settings().animate;`, and passed `reader.animate` to `end_touch` in `on_wheel` / `drag_end`.
- Keyed `MainView::Details(book_id)` and `AllManga` `open_group` transitions in `shell.rs` with zero-allocation tuple `ElementId`s.
- Added 120 ms `ease_out_cubic` fade transitions to `help_overlay` scrim (`src/ui/overlays.rs`) and reader HUD pill (`src/ui/reader.rs`).

---

## 4. Regression Tests Added

- [`src/motion.rs`](../../src/motion.rs): `kinetic_scroll_horizontal_diagonal_and_non_finite_safety`
- [`src/ui/scroll.rs`](../../src/ui/scroll.rs): `test_noop_and_moved_wheel_events_do_not_spin_animation_frames`
- [`src/tests.rs`](../../src/tests.rs):
  - `phase3_frame_delta_first_frame_smoothing_large_gap_and_idle_wake`
  - `phase3_reader_respects_settings_animate_false_across_sync`
  - `phase3_horizontal_and_diagonal_scroll_handle_inertia_boundaries`

---

## 5. Exact Validation Results

Executed inside `devenv shell`:
- `devenv shell cargo fmt --all -- --check` — **exit code 0**
- `devenv shell cargo check --all-targets` — **exit code 0**
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `devenv shell cargo test --all-targets` — **exit code 0**
  - `yomu` lib unit tests: **189 passed, 0 failed, 2 ignored**
  - `yomu` bin UI/integration tests: **257 passed, 0 failed, 16 ignored**
  - **Total:** **446 active tests passing**, 0 failed, 18 ignored benchmarks (+5 new Phase 3 tests over the 441 Phase 2 baseline).
- `devenv shell cargo build --release --bin yomu` — **exit code 0** (2m 34s)

---

## 6. Platform Limitations & Upstream Follow-Ups

- **Wayland / Windows / macOS Live Verification:** Headless `TestAppContext` tests validate timing, inertia math, boundary clamping, and `settings.animate`, but live Wayland touchpad feel, idle CPU wakeups, macOS AppKit native momentum, and Windows trackpad/wheel behavior require manual testing on physical hardware.
- **Upstream Follow-Up:** Continue tracking `gpui` / `gpui-kit` releases for native Linux/Windows trackpad `ScrollDelta::Pixels` momentum synthesis so `PlatformScrollController` can be retired.
