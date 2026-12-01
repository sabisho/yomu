# Yomu — Final Memory Efficiency Report (Phase E)

**Date:** 2026-12-01  
**Allocator:** `tikv-jemallocator` on Linux GNU (`madvise(MADV_DONTNEED)`); platform system allocators on macOS/Windows.

---

## 1. Memory Separation & Ownership Model

1. **CPU RAM (`RenderImage` + `pagecache::system_memory_budget()`):**
   - `RenderImage` retains decoded BGRA8 frames (`w * h * 4` bytes) for `handle_device_lost` recovery.
   - `system_memory_budget()` (`1/8th` RAM clamped to `[512 MiB, 3.0 GiB]`, cached once via `OnceLock`) bounds CPU `Page` cache residency.
2. **Estimated GPU VRAM (`estimated_gpu_texture_bytes` + `reader_vram_budget()`):**
   - `pagecache::estimated_gpu_texture_bytes(w, h, cpu_bytes)` accounts for `+33.3%` (`4/3×`) mipmap overhead on qualifying standalone pages (`max >= 1024 && min >= 256`).
   - `reader_vram_budget()` (`[384 MiB, 768 MiB]`) is a conservative policy cap for 4 GB VRAM GPUs—**not** live driver VRAM telemetry.
3. **Cover Cache (`BoundedCoverCache`):**
   - Capped at `128` entries / `96 MiB` during library browsing and trimmed to `32` entries / `24 MiB` on `open_book`, reclaiming up to `72 MiB` CPU + `72 MiB` VRAM while keeping recent covers hot.
4. **Zoom-Tier Pre-Upload Eviction (`sync_reader`):**
   - Evicts non-visible lower-tier pages immediately when `zoom_tier` increases so old and new tiers do not coexist.

---

## 2. Measured Memory Stability

- **Live Wayland Idle (`./target/release/yomu`):** `169.5 MiB` `VmRSS`.
- **Live Wayland 4K/6K CBZ Import (`test_phase_d1.cbz`):** Peak `224.4 MiB` `VmHWM`, settled `205.0 MiB` `VmRSS` (`19.4 MiB` reclaimed).
- **100 Open/Navigate/Close Cycles (`perf_stage5_deep_memory_and_ssd_io_audit --test-threads=1`):** `35.55 MB -> 36.57 MB` (`+1.02 MB` drift), `75 -> 75` FDs, `0` leaked textures; Full App `116.88 MB -> 112.90 MB`.
- **Unverified:** Live per-process driver VRAM byte counters remain **UNVERIFIED**.
