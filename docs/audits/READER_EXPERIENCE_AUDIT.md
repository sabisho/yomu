# Yomu — Reader Experience Audit (Phase G)

**Date:** 2026-12-01  
**Audited Files:** [`src/ui/reader.rs`](file:///home/sabisho/Projects/yomu/src/ui/reader.rs), [`src/ui/reader_state.rs`](file:///home/sabisho/Projects/yomu/src/ui/reader_state.rs), [`src/app/reader_controller.rs`](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs), [`src/app/keybindings.rs`](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs), [`src/ui/overlays.rs`](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs), [`src/vim.rs`](file:///home/sabisho/Projects/yomu/src/vim.rs)

---

## 1. Core Reading Modes & Interactions

- **Single-Page & Dual-Page Spreads:** Precomputed `SpreadPlan` handles cover isolation, `Auto` / `ForceSingle` / `ForceSpread` overrides, wide-page detection (`aspect >= 1.25`), and RTL/LTR visual ordering without per-frame allocations. **Already acceptable.**
- **Page Fitting, Zoom & Gestures:** Supports `Page`, `Width`, `Height`, `Original` fit modes (`Tab` cycles), cursor-anchored `Ctrl+Wheel` / pinch zoom, `+`/`-`/`0`, drag-to-pan, and `PlatformScrollController` kinetic glide. **Already acceptable.**
- **Continuous Vertical & Webcomics Modes:** `ContinuousLayoutCache` prefix-sums + `ReaderScrollHandle` scrollbar sync provide smooth continuous reading. **Already acceptable.**
- **Reading Progress & Fullscreen:** Progress persists asynchronously via `ProgressStore` (`progress.json`); `F` / `F11` and `reader-fullscreen-toggle` toggle fullscreen cleanly. **Already acceptable.**

---

## 2. Confirmed Reader UX Issues & Gaps

### Issue R1 [Functional Gap]: No Next/Previous Book (Volume) Navigation
- **Current Behavior:** Grepping `src/` confirms zero `next_book` / `prev_book` / `next_volume` actions. Reaching the last page of Volume 1 stops at the boundary; users must press `Esc`/`q`, return to the library, and open Volume 2 manually.
- **Problem:** Multi-volume manga series reading requires repetitive context switching back to the library at every volume boundary.
- **Recommendation:** Add `next_volume` / `prev_volume` resolution within the current `series` / directory group (natural-sorted), exposed via subtle end-of-book prompt/action or reader header/shortcut (`]` / `[` or `Shift+N` / `Shift+P`).

### Issue R2 [High-Impact Usability]: `?` Help Overlay (`HELP`) Ignores `vim_mode == false`
- **Current Behavior:** `src/ui/overlays.rs:111-147` defines `HELP` as a static Vim-centric table (`j, k, h, l`, `gg / G / [N]G`, `m[a] / '[a]`, `a / s / zh / z1`, `zt / zz / zb`) regardless of `vim_mode`.
- **Problem:** Non-Vim users pressing `?` inside the reader are shown shortcuts (`zh`, `z1`, `gg`, `zs`, `s` = Fit Width) that do not work when `vim_mode == false` (where `s` cycles Spread Override).
- **Recommendation:** Parameterize `help_dialog_content(colors, vim_mode)` just like `settings_view.rs::render_tab_shortcuts` so `?` shows accurate bindings for the active mode.

### Issue R3 [Minor Polish]: Hover-Only Reader Header (`reader_header`)
- **Current Behavior:** `reader_header` (`src/ui/reader.rs`) reveals on pointer hover over the top `56px` zone and pins open while `reader-layout-toggle` or `reader-fit-toggle` dropdowns are open.
- **Problem:** Keyboard-only or touch users without hover events have no explicit toggle shortcut for the reader header bar.
- **Recommendation:** Allow `i` (or a dedicated header toggle) to also reveal the header/progress HUD cleanly if touch/keyboard-only header access is desired.
