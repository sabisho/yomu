# Yomu — Phase F Cold Decode Benchmark Report

**Date:** 2026-12-01  
**Hardware:** Intel Core i5-10300H (4C/8T), 15 GiB RAM, NVIDIA GeForce GTX 1650 (Vulkan), NixOS Linux (`--release`, `rustc 1.99.0`)  
**Benchmark:** `perf_phase_f_cold_page_breakdown` (`src/tests.rs`)

---

## 1. Per-Format Cold Decode Latency (`2400 × 3600` Composite Manga Page -> Tier `2048`, `1365 × 2048`)

| Format & Color | Compressed Size | Median (`decode_reader_fit_bgra`) | Min | Max |
|---|---|---|---|---|
| **PNG Luma** | `4,346.6 KiB` | **`33.66 ms`** | `33.50 ms` | `34.00 ms` |
| **JPEG Luma** | `1,974.9 KiB` | **`43.16 ms`** | `42.85 ms` | `44.48 ms` |
| **PNG Color** | `12,678.2 KiB` | **`68.03 ms`** | `67.97 ms` | `68.83 ms` |
| **GIF Color** | `683.7 KiB` | **`74.12 ms`** | `73.95 ms` | `74.81 ms` |
| **JPEG Color** | `2,129.3 KiB` | **`82.03 ms`** | `81.44 ms` | `98.70 ms` |
| **WebP Color** | `1,643.1 KiB` | **`107.89 ms`** | `105.82 ms` | `109.35 ms` |

---

## 2. Stage Isolation (`2400 × 3600` JPEG Color -> `1365 × 2048`)

| Stage | Latency | Share of Cold Decode | Output Size |
|---|---|---|---|
| **Full-res JPEG decode (`zune-jpeg` -> BGRA)** | `56.65 ms` | `69.1%` | `33.0 MiB` |
| **`fast_image_resize` `CatmullRom` (CPU)** | `24.68 ms` | `30.1%` | `10.7 MiB` |
| **`fast_image_resize` `Mitchell` (CPU)** | `24.06 ms` | `-0.62 ms` vs CatmullRom | `10.7 MiB` |
| **`fast_image_resize` `Bilinear` (CPU)** | `19.54 ms` | `-5.14 ms` vs CatmullRom | `10.7 MiB` |
| **`fast_image_resize` `Box` (CPU)** | `17.35 ms` | `-7.33 ms` vs CatmullRom | `10.7 MiB` |
| **GPU Upload + Mipmap (`2048²` -> `4096²` range)** | `~4.5 ms` (`2048²`) vs `~15.6 ms` (`4096²`) | — | `14.2 MiB` vs `44.0 MiB` VRAM |

---

## 3. `zune-jpeg` Scaled IDCT Evaluation

Inspection of `zune-jpeg 0.5.15` and `zune-core 0.5.3` confirms that `idct_4x4` / `idct_1x1` are internal chroma-upsampling helpers and **no public scaled-IDCT API (`1/2`, `1/4`, `1/8`) exists** in `DecoderOptions`.
