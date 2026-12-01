# Yomu — Phase F Implementation & Decision Report

**Date:** 2026-12-01  
**Outcome:** All candidate optimizations evaluated and **intentionally rejected** under Phase F's evidence-only rule (*"If a proposed optimization provides insignificant gains or introduces visible quality degradation, reject it"*).

---

## 1. Candidates Evaluated & Decisions

1. **`zune-jpeg` Scaled IDCT (`1/2` / `1/4`):** **Not Available** — `zune-jpeg 0.5.15` / `zune-core 0.5.3` expose no public scaled-IDCT API.
2. **Removing CPU `CatmullRom` Resize in Favor of Full-Res + GPU Mipmaps:** **Rejected** — Saves only `~17 ms` net (`24.68 ms` CPU resize minus `~7.5 ms` larger GPU upload) while increasing CPU RAM and GPU VRAM by `3.1×` (`10.7 -> 33.0 MiB` CPU, `14.2 -> 44.0 MiB` VRAM on `2400×3600`), risking eviction thrashing under `reader_vram_budget()`.
3. **Replacing `CatmullRom` with `Bilinear` / `Box`:** **Rejected** — Saves only `5.14–7.33 ms` (`6–9%` of cold JPEG color decode) while sacrificing `CatmullRom` edge/screentone crispness.

---

## 2. Benchmark & Validation Results

- Added `perf_phase_f_cold_page_breakdown` (`#[ignore]`) in [src/tests.rs](file:///home/sabisho/Projects/yomu/src/tests.rs).
- `cargo fmt --all -- --check`: **exit 0**
- `cargo check --all-targets --all-features`: **exit 0**
- `cargo clippy --all-targets --all-features -- -D warnings`: **exit 0**
- `cargo test --all-targets`: **513 passed, 0 failed** (`223` lib + `290` bin; `20` ignored benchmarks; `533` total)
- `cargo build --release`: **exit 0**
- **Limitations:** Hardware-accelerated JPEG/WebP decoding (e.g. `libjpeg-turbo` C FFI) was not pursued because Yomu enforces `#![forbid(unsafe_code)]` and pure-Rust decoding where practical.
