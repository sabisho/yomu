# Yomu — Wayland Runtime UX & Interaction QA Report

**Environment:** Linux (`XDG_SESSION_TYPE=wayland`, `WAYLAND_DISPLAY=wayland-0`, `XDG_RUNTIME_DIR=/run/user/1000`), `devenv shell` (`rustc 1.99.0`), `target/debug/yomu` (`yomu 26.11.0`, `gpui-kit = 0.11.0`, `gpui-fast-linux = 0.1.13`).

---

## 1. Environment Capabilities & Testing Limitations

- **Live Wayland Socket Available:** `/run/user/1000/wayland-0` is active and accepts client connections from `yomu`.
- **Missing Automation & Capture Tools:** The environment has **no** Wayland input injection tools (`ydotool`, `wtype`, `xdotool`, `kdotool`), **no** screenshot capture tools (`grim`, `slurp`, `wayshot`, `spectacle`, `gnome-screenshot`), and **no** compositor IPC CLI (`hyprctl`, `niri`, `swaymsg`).
- **Impact on QA Scope:**
  - Live process launch, Wayland surface connection, `wgpu` initialization, background archive/folder import, persistence (`library.json`, `progress.json`, `covers/`), and `VmRSS` / thread behavior **were verified live** on `wayland-0`.
  - Interactive pointer/trackpad/keyboard input, visual screenshot inspection, window resizing/fullscreen transitions, and a 20–30 minute interactive reading session **could not be executed** on the live compositor from this terminal and are explicitly marked **UNVERIFIED** below.

---

## 2. Live Wayland Execution Results

### Test 1 — Empty Library Launch (`./target/debug/yomu` with isolated `XDG_DATA_HOME`)
- **Result:** Launched cleanly on `wayland-0` with empty `stderr`.
- **Metrics at 2s:** `VmRSS = 26,840 kB` (`VmHWM = 27,012 kB`), `Threads = 1`.
- **Shutdown:** Cleanly terminated on `SIGTERM` (exit code `143`).

### Test 2 — Opening a 40-Page Comic Folder (`./target/debug/yomu <comic_dir>`)
- **Result:** Launched cleanly on `wayland-0` with empty `stderr`.
- **Metrics at 2s:** `VmRSS = 26,832 kB`, `Threads = 1`, `CPU = 7.3%`.
- **Metrics at 8s:** `VmRSS = 247,564 kB` (`VmHWM = 247,564 kB`), `Threads = 27` (Wayland + `wgpu` + Tokio/background executors active), `CPU = 24.1%` (during initial cover/page decode), `0` errors on `stderr`.
- **Persistence Verified:** Created `$XDG_DATA_HOME/yomu/library.json` (1,163 bytes), `progress.json` (35 bytes), and `covers/` directory.
- **Shutdown:** Cleanly terminated on `SIGTERM` (exit code `143`).

---

## 3. Issue Classification

### Confirmed Bugs (Live Wayland)
- **None reproduced** in the live startup, folder-open, persistence, and `SIGTERM` lifecycle checks.

### Visual Polish Opportunities
- None newly observed (visual inspection on `wayland-0` could not be performed without screenshot capture tools).

### Platform Limitations
- **No Wayland Input/Screenshot Tooling in Environment:** `ydotool`, `wtype`, `grim`, `wayshot`, `hyprctl`, `niri`, and `swaymsg` are not installed, preventing automated or scripted compositor-level UI driving and screenshot capture.
- **Linux Wayland `ScrollEvent.touch_phase` (`gpui-fast-linux 0.1.13`):** As established in prior source inspection, Wayland pointer/trackpad scroll events always carry `TouchPhase::Moved` without `Started`/`Ended`, so trackpad horizontal swipe separation relies on `SWIPE_GESTURE_TIMEOUT` (`150 ms`).

### Issues That Could Not Be Reproduced / Unverified Interactive Flows
Because compositor input injection and screenshots are unavailable in this environment, the following interactive flows remain **UNVERIFIED** on the live Wayland compositor (though their state/logic paths pass in headless `gpui_kit::TestAppContext` tests):
- Library/Continue Reading/Details/Settings visual layout, scrolling, selection, context menus, and window resizing/fullscreen transitions.
- Reader hover-reveal top toolbar, layout/fit dropdown attachment, pinch-to-zoom, live two-finger trackpad swiping, and rapid consecutive navigation.
- Dialog/overlay visual layering, screen-edge popover clamping, and live keyboard focus restoration.
- Extended 20–30 minute interactive CBZ reading session for live Wayland `wgpu` texture memory stability.

---

## 4. Code Changes & Validation Results

No code changes were required during this Wayland QA pass (existing build and test baseline from the preceding audits remained intact: `cargo fmt --all -- --check`, `cargo check --all-targets`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test --all-targets` with **465 passed, 0 failed, 18 ignored**).
