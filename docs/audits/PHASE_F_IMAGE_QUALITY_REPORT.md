# Yomu — Phase F Image Quality & GPU Mipmap Trade-Off Report

**Date:** 2026-12-01  
**Reference Methodology:** Independent `Lanczos3` / `Triangle` reference + 8×8 local-windowed SSIM (`phase_d_gpu_bench`), plus `test_manga_screentone_and_line_art_psnr_metrics` (`src/imaging.rs`).

---

## 1. CPU `CatmullRom` + GPU Mipmaps vs. Alternative Policies

| Policy | Cold Latency (`2400×3600` JPEG Color) | CPU RAM / GPU VRAM (with mipmaps) | Quality & High-Zoom Verdict |
|---|---|---|---|
| **Current: CPU `CatmullRom` to Tier `2048` + GPU Mipmaps** | `82.03 ms` decode+resize + `~4.5 ms` GPU | `10.7 MiB` / `14.2 MiB` | **Accepted:** `PSNR > 40 dB` (`CatmullRom`) + `0.9629–0.9853` SSIM on GPU downscales; fits `10+` pages inside `reader_vram_budget()`. |
| **Skip CPU Resize (Full-Res + GPU Mipmaps)** | `56.65 ms` decode + `~12 ms` GPU (`~17 ms` net savings) | `33.0 MiB` / `44.0 MiB` (**`3.1×` higher**) | **Rejected:** `3.1×` RAM/VRAM bloat causes premature `reader_vram_budget()` eviction on `3000×4500`–`4000×6000` scans. |
| **CPU `Bilinear` / `Box` to Tier `2048` + GPU Mipmaps** | `76.9–74.7 ms` (`-5.1 to -7.3 ms`, `6–9%`) | `10.7 MiB` / `14.2 MiB` | **Rejected:** Insignificant `5–7 ms` gain at the expense of softer line art and lower screentone sharpness vs `CatmullRom`. |

---

## 2. Conclusion

Retaining CPU `CatmullRom` pre-scaling to layout tiers (`[1024..6144]`, with `scale >= 0.90` near-native bypass) paired with Phase D's standalone mipmapped GPU textures provides the optimal balance of cold latency (`33.7–82.0 ms`), memory efficiency (`3.1×` smaller than full-res), and screentone/text fidelity.
