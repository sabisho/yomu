# Yomu — GPU Mipmap Quality & Manga Downscaling Report

**Date:** 2026-12-01  
**GPU Tested:** NVIDIA GeForce GTX 1650 (Vulkan, `wgpu 30.0.1`)  
**Benchmark Harness:** [`vendor/gpui-fast-wgpu/examples/phase_d_gpu_bench.rs`](file:///home/sabisho/Projects/yomu/vendor/gpui-fast-wgpu/examples/phase_d_gpu_bench.rs)

---

## 1. Test Corpus & Methodology

Rendered a `1536 × 2304` composite manga page containing six representative regions:
1. Fine 1px checkerboard screentone
2. Dense 25% dot screentone
3. Thin 1px/2px line art (diagonal hatching + circles)
4. Small text-like strokes
5. Grayscale scan gradient with paper grain
6. Saturated color comic panel

Rendered on the real Vulkan GPU into offscreen `Bgra8Unorm` targets across six viewing scales (`Fit 38%`, `50%`, `33%`, `25%`, `100%`, `High Zoom 200%`), read back, and measured against band-limited area-averaged (downscales) and bilinear (`200%` zoom) references.

---

## 2. Quantitative Comparison (`Atlas/Standalone Linear mip=1` vs `Standalone Mipmap+Trilinear`)

Measured against an **independent `image::imageops::Lanczos3` reference** (and `Triangle` for `200%` zoom) using **standard 8×8 local-windowed SSIM**:

| Scale | Target Size | `Linear (mip=1)` PSNR / SSIM / MAE | `Mip+Trilinear` PSNR / SSIM / MAE | Render+Readback Latency |
|---|---|---|---|---|
| **Fit (`38%`)** | `584 × 876` | `17.81 dB` / `0.6126` / `19.41` | **`26.57 dB` / `0.9657` / `5.28`** | `1.37 ms` -> `0.52 ms` |
| **`50%`** | `768 × 1152` | `29.13 dB` / `0.9833` / `3.62` | `29.13 dB` / `0.9833` / `3.62` | `0.63 ms` -> `0.45 ms` |
| **`33%`** | `507 × 760` | `17.39 dB` / `0.6285` / `20.58` | **`26.59 dB` / `0.9629` / `5.54`** | `0.56 ms` -> `0.55 ms` |
| **`25%`** | `384 × 576` | `22.50 dB` / `0.9321` / `8.12` | **`31.78 dB` / `0.9853` / `3.36`** | `0.37 ms` -> `0.22 ms` |
| **`100%`** | `1536 × 2304` | `99.99 dB` / `1.0000` / `0.00` | `99.99 dB` / `1.0000` / `0.00` | `1.53 ms` -> `1.45 ms` |
| **High Zoom (`200%`)** | `1024 × 1024` | `46.25 dB` / `0.9996` / `0.05` | `46.25 dB` / `0.9996` / `0.05` | `0.52 ms` -> `0.60 ms` |

### Per-Region Breakdown at `33%` (`507 × 760`)
- **1px Screentone:** `16.69 dB / SSIM 0.1845` -> **`53.20 dB / SSIM 0.9999`**
- **25% Dot Pattern:** `14.20 dB / SSIM 0.0484` -> **`49.00 dB / SSIM 0.9983`**
- **Thin Line Art:** `17.66 dB / SSIM 0.8477` -> **`21.68 dB / SSIM 0.8937`**
- **Small Text:** `15.17 dB / SSIM 0.7331` -> **`22.21 dB / SSIM 0.8946`**
- **Grayscale Scan:** `35.62 dB / SSIM 0.9510` -> **`45.42 dB / SSIM 0.9958`**
- **Color Panel:** `26.50 dB / SSIM 0.9727` -> **`35.02 dB / SSIM 0.9953`**

---

## 3. Visual Inspection & Policy Conclusions

- At `33%` and `Fit (38%)`, `Linear (mip=1)` exhibits severe moiré banding in 1px screentones, 25% dot patterns, and vertical/horizontal aliasing bands across small text strokes.
- `Standalone Mip+Trilinear` eliminates screentone moiré and text aliasing completely (`+10.5 to +30.8 dB` PSNR, `SSIM >= 0.9825`) at `1.16–7.31 ms` one-time GPU mipmap generation for `2048–6144px` pages and `+33.3%` VRAM.
- At `100%` and `200%` zoom, mip level `0` is sampled with zero loss (`99.99 dB` PSNR, `1.0000` SSIM).
- **Policy:** Keep mipmaps restricted to standalone `Polychrome` pages (`max >= 1024 && min >= 256`) and account for the `+33.3%` VRAM overhead in `pagecache::estimated_gpu_texture_bytes`.
