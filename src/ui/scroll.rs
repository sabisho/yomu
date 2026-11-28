//! Cross-platform momentum scrolling abstraction for GPUI and GPUI Kit.
//!
//! # Platform Momentum Scrolling Architecture
//!
//! - **macOS**: GPUI's AppKit backend translates macOS window server inertial events
//!   into an ongoing stream of `ScrollEvent`s with `ScrollDelta::Pixels` and
//!   `TouchPhase::Moved` / `TouchPhase::Ended`. GPUI's `overflow_y_scroll()` and
//!   `ScrollHandle` therefore natively receive OS-level momentum without extra code.
//!   Layering a secondary software simulation on macOS causes duplicate acceleration
//!   and runaway inertia. Therefore, on macOS, this controller acts as a no-op
//!   pass-through, preserving native framework behavior.
//!
//! - **Linux (Wayland & X11) and Windows**: The host operating systems and window managers
//!   do not synthesize inertial scroll events after fingers lift from trackpads.
//!   GPUI's platform layers currently dispatch only raw physical deltas during active
//!   contact and do not generate momentum decay. To achieve parity with native desktop
//!   standards, this module provides a safe, minimal, framework-native fallback using
//!   standard GPUI public APIs (`ScrollHandle`, `ScrollEvent`, and analytical
//!   exponential decay).
//!
//! - **Mouse Wheels vs Trackpads**: Conventional mouse-wheel input (`ScrollDelta::Lines`)
//!   is discrete and never receives trackpad inertia. Only continuous pixel deltas
//!   (`ScrollDelta::Pixels`) from trackpads or touch surfaces participate in velocity
//!   tracking and kinetic glide.
//!
//! # Upstream Tracking
//!
//! TODO: Replace and refine cross-platform momentum scrolling using official GPUI/GPUI Kit support.
//!
//! 1. Monitor official GPUI and GPUI Kit releases, documentation, and upstream changes
//!    for native momentum-scrolling support on Linux and Windows, as well as improvements
//!    to the existing macOS implementation.
//! 2. Reassess the temporary Linux/Windows fallback when official APIs become available.
//! 3. Replace the fallback with the official implementation wherever appropriate.
//! 4. Use the official API consistently across platforms while preserving platform-native
//!    behavior and user scrolling preferences.
//! 5. Remove obsolete fallback code and redundant abstractions after migration.
//! 6. Test mouse wheels, trackpads, momentum decay, scrolling responsiveness, and interaction
//!    with the library layout on all supported operating systems.
//! 7. Document the upstream capability, version or commit that enables the migration,
//!    implementation changes, and validation results.

#![forbid(unsafe_code)]

use std::time::Instant;

use gpui_kit::{ScrollDelta, ScrollEvent, ScrollHandle, TouchPhase, point, px};

use yomu::motion::{self, KineticScroll};

/// Central controller managing cross-platform momentum scrolling for a `ScrollHandle`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformScrollController {
    /// Kinetic tracker state machine (velocity sampling + analytical exponential decay).
    pub kinetic: KineticScroll,
    /// Whether an inertial glide is actively stepping.
    is_animating: bool,
}

impl Default for PlatformScrollController {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformScrollController {
    /// Creates a new platform scroll controller.
    pub const fn new() -> Self {
        Self {
            kinetic: KineticScroll::new(),
            is_animating: false,
        }
    }

    /// Whether this platform natively receives momentum scroll events from GPUI.
    #[inline(always)]
    pub const fn has_native_momentum() -> bool {
        cfg!(target_os = "macos")
    }

    /// Resets all momentum, velocity samples, and animation state.
    pub fn reset(&mut self) {
        self.kinetic.reset();
        self.is_animating = false;
    }

    /// Cancels active inertia immediately (e.g. on finger touch-down or mouse press)
    /// without clearing historical velocity tracking.
    pub fn cancel_inertia(&mut self) {
        self.kinetic.cancel_inertia();
        self.is_animating = false;
    }

    /// True if an inertial glide simulation is actively animating.
    #[cfg(test)]
    #[inline]
    pub fn is_animating(&self) -> bool {
        self.is_animating
    }

    /// True if gesture velocity tracking is actively awaiting finger release/stillness timeout.
    #[inline]
    pub fn is_awaiting_release(&self) -> bool {
        self.kinetic.is_awaiting_release()
    }

    /// Ingests a `ScrollEvent` for a given `ScrollHandle`.
    ///
    /// Returns `true` if inertia started immediately and an animation frame should be requested.
    /// When `self.is_awaiting_release()` is true on Linux/Windows, callers should schedule a
    /// single stillness-timeout check rather than spinning `request_animation_frame()`.
    pub fn handle_wheel(&mut self, event: &ScrollEvent, _scroll_handle: &ScrollHandle) -> bool {
        // On macOS, native momentum is provided by AppKit/GPUI. Do not layer software inertia.
        if Self::has_native_momentum() {
            return false;
        }

        // Discrete mouse wheel notches (ScrollDelta::Lines) must never trigger trackpad inertia.
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(_) => {
                self.reset();
                return false;
            }
        };

        let now = Instant::now();

        // New gesture begins or cancelled: reset tracker.
        if event.touch_phase == TouchPhase::Started || event.touch_phase == TouchPhase::Cancelled {
            self.reset();
            return false;
        }

        // Check if an explicit Ended phase arrived to launch momentum.
        if event.touch_phase == TouchPhase::Ended {
            if dx.is_finite() && dy.is_finite() && (dx.abs() > 0.001 || dy.abs() > 0.001) {
                self.kinetic.push_motion(now, dx, dy);
            }
            if self.kinetic.end_touch(now, true) {
                self.is_animating = true;
                return true;
            } else {
                self.reset();
                return false;
            }
        }

        // Ignore zero/no-op or non-finite wheel deltas without waking the animation loop.
        if !dx.is_finite() || !dy.is_finite() || (dx.abs() <= 0.001 && dy.abs() <= 0.001) {
            return false;
        }

        // Track displacement while moving; stillness detection is driven by a coalesced timer.
        self.kinetic.push_motion(now, dx, dy);
        false
    }

    /// Checks if a stillness timeout elapsed after touch movement on platforms where
    /// `TouchPhase::Ended` is not dispatched (such as Wayland or X11).
    ///
    /// Returns `true` if inertia was launched from the detected stillness.
    pub fn check_stillness_timeout(&mut self, now: Instant) -> bool {
        if Self::has_native_momentum() {
            return false;
        }

        if self.kinetic.check_stillness_timeout(now, true) {
            self.is_animating = true;
            true
        } else {
            false
        }
    }

    /// Steps the inertial simulation by `dt` seconds for the target `ScrollHandle`.
    ///
    /// Updates both horizontal and vertical `ScrollHandle` offsets using the exact analytical
    /// integral displacement, clamping each axis independently against scroll boundaries.
    /// Returns `true` if inertia is still active and requires another frame; `false` when finished.
    pub fn step(&mut self, dt: f32, scroll_handle: &ScrollHandle) -> bool {
        if Self::has_native_momentum() || !self.is_animating {
            self.is_animating = false;
            return false;
        }

        let dt = motion::clamp_frame_dt(dt);
        if dt <= 0.0 {
            return true;
        }

        if let Some((dx, dy)) = self.kinetic.step(dt) {
            let current_offset = scroll_handle.offset();
            let max_offset = scroll_handle.max_offset();

            let (new_x, hit_x) = if max_offset.x > px(0.0) {
                let raw_x = current_offset.x + px(dx);
                let clamped_x = raw_x.clamp(-max_offset.x, px(0.0));
                let hit = (raw_x >= px(0.0) && dx > 0.0) || (raw_x <= -max_offset.x && dx < 0.0);
                (clamped_x, hit)
            } else {
                (current_offset.x, dx.abs() > 0.0)
            };

            let (new_y, hit_y) = if max_offset.y > px(0.0) {
                let raw_y = current_offset.y + px(dy);
                let clamped_y = raw_y.clamp(-max_offset.y, px(0.0));
                let hit = (raw_y >= px(0.0) && dy > 0.0) || (raw_y <= -max_offset.y && dy < 0.0);
                (clamped_y, hit)
            } else {
                (current_offset.y, dy.abs() > 0.0)
            };

            scroll_handle.set_offset(point(new_x, new_y));
            if hit_x || hit_y {
                self.kinetic.clamp_velocity(hit_x, hit_y);
            }

            if self.kinetic.has_active_inertia() {
                self.is_animating = true;
                return true;
            }
        }

        self.is_animating = false;
        false
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn test_platform_detection() {
        if cfg!(target_os = "macos") {
            assert!(PlatformScrollController::has_native_momentum());
        } else {
            assert!(!PlatformScrollController::has_native_momentum());
        }
    }

    #[test]
    fn test_controller_state_transitions() {
        let mut controller = PlatformScrollController::new();
        assert!(!controller.is_animating());

        let now = Instant::now();
        // Record motion
        controller.kinetic.push_motion(now, 0.0, 50.0);
        controller
            .kinetic
            .push_motion(now + Duration::from_millis(16), 0.0, 75.0);

        // Stillness timeout should trigger inertia on Linux/Windows
        let trigger_time = now + Duration::from_millis(60);
        if !PlatformScrollController::has_native_momentum() {
            assert!(controller.check_stillness_timeout(trigger_time));
            assert!(controller.is_animating());

            controller.cancel_inertia();
            assert!(!controller.is_animating());
        }
    }

    #[test]
    fn test_noop_and_moved_wheel_events_do_not_spin_animation_frames() {
        if PlatformScrollController::has_native_momentum() {
            return;
        }
        let mut controller = PlatformScrollController::new();
        let handle = ScrollHandle::new();

        let zero_event = ScrollEvent {
            position: point(px(10.), px(10.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(0.))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        };
        assert!(!controller.handle_wheel(&zero_event, &handle));
        assert!(!controller.is_awaiting_release());
        assert!(!controller.is_animating());

        let nan_event = ScrollEvent {
            position: point(px(10.), px(10.)),
            delta: ScrollDelta::Pixels(point(px(f32::NAN), px(10.))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        };
        assert!(!controller.handle_wheel(&nan_event, &handle));
        assert!(!controller.is_awaiting_release());

        let move_event = ScrollEvent {
            position: point(px(10.), px(10.)),
            delta: ScrollDelta::Pixels(point(px(-30.), px(-20.))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        };
        // Moved events record velocity and await release/stillness without spinning animation frames.
        assert!(!controller.handle_wheel(&move_event, &handle));
        assert!(controller.is_awaiting_release());
        assert!(!controller.is_animating());
    }
}
