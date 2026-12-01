# Yomu — Final Optimization Recommendations & Classification (Phase E)

**Date:** 2026-12-01  
**Policy:** No speculative optimizations. Only recommend changes backed by measured evidence.

---

## 1. Classification Matrix

| Area / Item | Classification | Justification & Evidence |
|---|---|---|
| **Local `gpui-fast-wgpu` vendor patch** | **Acceptable trade-off** | ~200 LOC isolated delta; eliminates `11–144 MiB` UI-thread copies and adds standalone mipmapped pages (`+8.76 to +9.28 dB` PSNR). |
| **Standalone threshold (`max >= 1024 \|\| area >= 786_432`)** | **No action required** | Keeps `400×600` covers in batched `WgpuAtlas` while isolating `1024..6144` reader pages. |
| **Mipmap policy (`max >= 1024 && min >= 256`)** | **No action required** | `0.34–0.43 ms` CPU submit; zero tile-edge bleeding; clean format fallback. |
| **Separate CPU RAM & GPU VRAM policy budgets** | **Acceptable trade-off** | `reader_vram_budget()` (`[384, 768] MiB`) + `estimated_gpu_texture_bytes` (`4/3×`) bounds 4 GB GPUs without driver telemetry. |
| **Zoom-tier pre-upload eviction & `ARCHIVE_POOL`** | **No action required** | Prevents 2× zoom-in spikes and eliminates redundant ZIP central directory parses. |
| **CPU `CatmullRom` decode+resize (`121–171 ms` E2E)** | **Measurable optimization opportunity** | Largest remaining CPU cost (`~321 ms` resize-only for `3000×4500`). |
| **`wgpu::Queue::write_texture` internal staging copy** | **Acceptable trade-off** | `3.3 ms` at `2048²`, `33 ms` at `6144²`; custom `StagingBelt` adds high complexity for little gain under `MAX_READER_TEXTURE_DIM = 6144`. |
| **`RenderImage` CPU backing retention** | **Acceptable trade-off** | Needed for `handle_device_lost`; safely bounded by `reader_vram_budget()`. |
| **Live driver VRAM & compositor scanout pacing** | **Unverified behavior** | `vulkaninfo`, `perf`, `grim`, `wtype`/`ydotool` unavailable in this environment. |

---

## 2. Prioritized Future Recommendations (Only If Needed)

### R1. Evaluate `zune-jpeg` 1/2 IDCT Scaling or Lighter CPU Filter When GPU Mipmaps Are Active (Medium Priority)
- **Expected Benefit:** Could reduce `3000×4500 -> 1365×2048` decode+resize latency from `~170 ms` toward `~80–110 ms` (`~35–50%` faster cold page turns).
- **Implementation Complexity:** Low–Medium (`src/imaging.rs`).
- **Regression Risk:** Medium — must verify screentone PSNR/SSIM visually on real manga scans (`test_manga_screentone_and_line_art_psnr_metrics`).
- **Required Justification Measurement:** Benchmark E2E decode+GPU render PSNR/SSIM comparing `CatmullRom` vs `Triangle`/IDCT-1/2 + GPU mipmaps on real manga scans.

### R2. Capture Live Wayland Compositor & VRAM Telemetry in a Full Profiling Environment (Low Priority)
- **Expected Benefit:** Closes the remaining **UNVERIFIED** gap on physical scanout jitter and driver VRAM residency.
- **Implementation Complexity:** Zero code changes (run with `perf`, `vulkaninfo` / `nvidia-smi`, and Wayland frame-timing tools).
- **Regression Risk:** None.
