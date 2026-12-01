# Phase 2 — Reader Reliability, State Correctness & Edge Cases Implementation Report

**Date:** 2026-11-29  
**Scope:** Reader state transitions, spread layout settling, continuous loading/error states, reader info pill, HUD timer invalidation, non-Vim Space behavior, quitting guards, and `reset_settings` reader sync.  
**Baseline (post-Phase 1):** 475 active tests passing (207 lib + 268 bin; 18 ignored).

---

## 1. Verified Findings & Root Causes

### Critical Reader Issues

1. **Stuck page transitions on secondary spread page failure (`src/ui/reader_state.rs`) — Confirmed & Fixed**
   - **Root Cause:** `Reader::advance_animations` only checked `self.failed.contains_key(&self.page)`. In double-page spread mode, when the secondary page of `active_visual_spread()` failed to decode while `self.page` succeeded, `ready` remained `false` and the transition stayed frozen with `outgoing` on screen.
   - **Fix:** Compute `active_failed` across all pages required by the active spread (`left_page` and `right_page`, or the single page fallback) and cancel the transition if any required page failed.

2. **Continuous reader missing loading and empty states (`src/ui/reader.rs`) — Confirmed & Fixed**
   - **Root Cause:** In `render_reader`, the `reader.continuous` branch skipped `reader_loading` when `reader.pages.is_none()` and `reader_error("No pages found in archive", ...)` when `reader.total == 0`.
   - **Fix:** Extracted `continuous_canvas_state(reader)` (`Loading | Empty | Pages`) and rendered `reader_loading` and `reader_error("No pages found in archive", ...)` before the continuous page loop.

3. **Premature `Arrive` consumption in double-page spreads (`src/ui/reader_state.rs`) — Confirmed & Fixed**
   - **Root Cause:** In `Reader::settle`, when one page of a two-page spread had `orig_sizes` and the other was `None`, `settle` substituted `(l, l)` or `(r, r)` and immediately called `self.arrive.take()`. When the missing page's dimensions arrived later (e.g., a taller page on a backward turn with `Arrive::End`), `arrive` had already been lost.
   - **Fix:** Only consume `self.arrive.take()` once both sides of the spread have known dimensions (`orig_sizes`) or have failed (`self.failed`). While waiting on the second page's dimensions, apply `layout::arrival_offset(arrive, max)` provisionally without consuming `self.arrive`.

### Additional Reader Issues

4. **Double-page info pill page indicator (`src/ui/reader.rs`) — Confirmed & Fixed**
   - **Fix:** Replaced `"{} / {}"` (`reader.page + 1`, `reader.total`) in the `show_info` pill with `reader.current_page_str()` (which already formats `"X / total"` or `"X–Y / total"`), matching `reader_header`.
5. **Pinch zoom HUD timer invalidation (`src/app/reader_controller.rs`) — Confirmed & Fixed**
   - **Fix:** Incremented `self.hud_seq = self.hud_seq.wrapping_add(1)` in the `!commit` (`TouchPhase::Moved`) branch of `zoom_to_inner` so a prior `show_hud` timer cannot clear an active pinch zoom HUD.
6. **Non-Vim `Space` / `S-Space` behavior (`src/app/keybindings.rs`) — Confirmed & Fixed**
   - **Fix:** Changed non-Vim `"space"` and `"S-space"` from unconditional `turn_by` to `self.scroll(Dir::Down/Up, Amount::Page, 1, vp, cx)`, matching `HELP` (`"Space / Shift+Space": "Scroll one viewport down or up."`) and Vim mode.
7. **Missing `is_quitting` guards on reader layout setters (`src/app/reader_controller.rs`) — Confirmed & Fixed**
   - **Fix:** Added `if self.is_quitting { return; }` guards to `set_page_layout`, `set_reading_direction`, `set_first_page_is_cover`, `set_spread_ratio_threshold`, and `set_page_spread_override`.
8. **Duplicated continuous/webcomics reset/save/HUD logic (`src/app/reader_controller.rs`) — Confirmed & Fixed**
   - **Fix:** Unified `set_continuous` and `set_webcomics` through `apply_continuous_webcomics_change`.
9. **`reset_settings` reader state sync (`src/app/theme_controller.rs`) — Confirmed & Fixed**
   - **Fix:** Synced `self.view_mode_grid = defaults.view_mode_grid`, and on an open `self.reader` synced `page_layout`, `reading_direction`, `first_page_is_cover`, `spread_ratio_threshold`, `rebuild_spread_plan()`, and `cancel_transition()`.

---

## 2. Files Modified

- `src/ui/reader_state.rs`
- `src/ui/reader.rs`
- `src/app/reader_controller.rs`
- `src/app/keybindings.rs`
- `src/app/theme_controller.rs`
- `src/tests.rs`

---

## 3. Regression Tests Added

- `ui::reader_state::tests::test_advance_animations_cancels_on_primary_or_secondary_spread_failure`
- `ui::reader_state::tests::test_settle_preserves_arrive_until_both_spread_dimensions_known_in_ltr_and_rtl`
- `ui::reader::tests::continuous_canvas_state_distinguishes_loading_empty_and_pages`
- `tests::test_phase2_continuous_loading_empty_and_non_vim_space_and_reset_settings`

---

## 4. Validation Results (`devenv shell`)

| Command | Exit Code | Result |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | `0` | Passed cleanly |
| `devenv shell cargo check --all-targets` | `0` | Passed cleanly |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | `0` | Passed with 0 warnings |
| `devenv shell cargo test --all-targets` | `0` | **479 active tests passed**, 0 failed (lib: 207 passed, 2 ignored; bin: 272 passed, 16 ignored) |
| `devenv shell cargo build` | `0` | Built `yomu` dev target cleanly (`17.10s`) |

**Wayland Live Testing:** Not performed in this headless CLI session (**UNVERIFIED**).
