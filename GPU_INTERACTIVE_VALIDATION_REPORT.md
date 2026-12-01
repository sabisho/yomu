# Yomu — GPU Interactive & Wayland Validation Report (Phase D.1)

**Date:** 2026-12-01  
**Environment:** NixOS Linux (`x86_64`, Wayland `wayland-0`), NVIDIA GeForce GTX 1650 (Vulkan), `rustc 1.99.0`, `--release` (`lto = "thin"`)

---

## 1. Live Wayland Release Binary Validation (`./target/release/yomu`)

Launched `./target/release/yomu test_phase_d1.cbz` (containing `2048×3072`, `4096×6144`, and `2048×3072` PNG pages) on `wayland-0` with isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME`:

| Time | `VmRSS` | `VmHWM` | Threads | Voluntary Ctx Switches | Stderr/Stdout Errors |
|---|---|---|---|---|---|
| `t = 3 s` | `210,496 kB` (`205.6 MiB`) | `229,796 kB` (`224.4 MiB`) | `24` | `547` | `0` |
| `t = 6 s` | `210,188 kB` (`205.3 MiB`) | `229,796 kB` | `24` | `966` | `0` |
| `t = 9 s` | `209,948 kB` (`205.0 MiB`) | `229,796 kB` | `24` | `1,328` | `0` |
| `t = 12 s` | `209,944 kB` (`205.0 MiB`) | `229,796 kB` | `24` | `1,690` | `0` |

- `jemalloc` (`madvise(MADV_DONTNEED)`) reclaimed `~19.4 MiB` of transient `4096×6144` import/cover buffers back to the OS.
- Process remained healthy with zero panics or Vulkan/Wayland errors and exited cleanly on `SIGTERM`.

---

## 2. Simulated Interactive Reader Workflows (`TestAppContext`)

Validated via `test_phase_d1_interactive_workflows_and_budget_pressure` in [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs) across 3 repeated open/close cycles:
- **Single-page rapid navigation** (`right right left`)
- **Double-page spreads** (`d right left d`)
- **Continuous scrolling** (`set_continuous(true)` -> `down down up` -> `set_continuous(false)`)
- **Rapid zoom-in / zoom-out & fit-mode changes** (`= = - f` + `reset_zoom`)
- **Result:** Estimated GPU VRAM (`estimated_gpu_texture_bytes`) remained within `reader_vram_budget()` (`[384, 768] MiB` + single-spread slack), `reader` cleared to `None`, and `garbage` drained to `0` (`0` leaked textures).

---

## 3. Explicitly Unverified Behavior

- `wtype`, `ydotool`, `grim`, and `xdotool` are not installed in this environment. External Wayland key/pointer injection into a live window, live compositor frame-timing telemetry, and physical driver VRAM byte counters remain **UNVERIFIED**.
