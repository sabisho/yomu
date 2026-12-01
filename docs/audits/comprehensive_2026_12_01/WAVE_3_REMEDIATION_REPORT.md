# Yomu — Wave 3 Remediation Report

**Date:** 2026-12-01  
**Base Commit:** `b5a740d59305b19cfb522d1922cf1d3783ea0b31` (combined Wave 1 + Wave 2 + Wave 3 uncommitted working tree, ready for review)  
**Scope:** Wave 3 — `AUDIT-008` (UI/UX Details Reachability), `AUDIT-009` (Search Focus & Click Lifecycle), `AUDIT-010` (Modal `dialog-layer` Keyboard Handling)

---

## 1. Findings Investigated & Resolved

| ID | Severity | Status | Changed Files | Regression Tests |
|---|---|---|---|---|
| `AUDIT-008` | HIGH | **FIXED** | `src/menu.rs`, `src/app/actions.rs` | `menu::tests::details_menu_entry_is_always_present_and_enabled`, `app::actions::tests::test_audit_008_book_action_details_opens_details_view` |
| `AUDIT-009` | HIGH | **FIXED** | `src/ui/toolbar.rs`, `src/app/state.rs`, `src/app/keybindings.rs`, `src/main.rs` | `app::actions::tests::test_audit_009_search_focus_click_typing_and_escape_lifecycle` |
| `AUDIT-010` | HIGH | **FIXED** *(AlertDialog `Enter` contract preserved)* | `src/main.rs`, `src/app/keybindings.rs`, `src/app/actions.rs` | `app::actions::tests::test_audit_010_modal_dialog_layer_shortcuts_tab_and_focus_restoration` |

---

## 2. Verified Root Causes & Implementation Details

- **`AUDIT-008` (`src/menu.rs`, `src/app/actions.rs`):** `MainView::Details(id)` was only wired to the 3-book Up Next queue in `ContinueReading`. Added `BookAction::Details` (`"View Details"`, `enabled: true`) to `book_menu` (with `confirmation` returning `None`) and handled `BookAction::Details` in `append_book_menu_entries`, `run_book_action`, and `perform_book_action` to navigate to `MainView::Details(id)`.
- **`AUDIT-009` (`src/ui/toolbar.rs`, `src/app/state.rs`, `src/app/keybindings.rs`, `src/main.rs`):** `search_active` was not synced with mouse-click focus on `main-search-input`, and clicking inside the search box bubbled `MouseDownEvent` to `Yomu::render`'s root `.on_mouse_down` (`deactivate_search`). Added `Yomu::is_search_focused(window, cx)` querying GPUI's ground-truth `FocusHandle::is_focused(window)`, stopped `MouseButton::Left` propagation on `main-search-input-box` in `render_main_toolbar`, guarded `/` activation with `!search_focused` in `on_library_key`, and checked `this.search_active || this.is_search_focused(window, cx)` in root `on_mouse_down`.
- **`AUDIT-010` (`src/main.rs`, `src/app/keybindings.rs`, `src/app/actions.rs`):** `SettingsModal`, `open_properties_dialog`, and `open_help_dialog` previously stole initial focus back to `Yomu.focus_handle` outside `Root`'s `dialog-layer`, breaking `Tab` traversal and losing modal shortcuts (`1`–`6`, `j`/`k`, `q`) once focus moved into `dialog-layer`. Added `Yomu::key_token_from_event`, moved initial focus to `modal_focus` inside `dialog-layer` for `SettingsModal`, `Properties`, and `Help`, forwarded non-`tab`/`S-tab`/`C-q` keys to `on_overlay_key`, and re-focused `modal_focus` on `SettingsModal` tab changes so unmounted tab controls don't drop focus. Preserved `initial_focus` and `"enter" | "y"` on `Overlay::Confirm` / `AlertDialog` because `src/tests.rs` (`lines 714, 779, 6202, 10402, 11101`) explicitly tests `Enter`-to-confirm on `RemoveBooks`, `ResetSettings`, and `ClearAllData`.

---

## 3. Validation Matrix (`devenv shell`)

| Command | Result | Details |
|---|---|---|
| `devenv shell cargo fmt --all -- --check` | **PASS (exit 0)** | Clean |
| `devenv shell cargo check --all-targets` | **PASS (exit 0)** | Clean |
| `devenv shell cargo clippy --all-targets --all-features -- -D warnings` | **PASS (exit 0)** | Zero warnings |
| `devenv shell cargo test --all-targets` | **PASS (exit 0)** | **545 active tests passed** (228 lib + 317 bin), 0 failed, 20 ignored (565 total) |
| `devenv shell cargo build --release` | **PASS (exit 0)** | Built in 2m 31s |
| `devenv shell cargo test -p gpui-fast-wgpu` | **FAIL (exit 101)** | Pre-existing upstream missing `../../../../gpui/src/fast/rounded_clip_fixtures.rs` |

- **Linux/Wayland Runtime Verification:** Interactive Wayland GUI driving (`wtype`/`ydotool` + `grim`) for mouse/Tab/dialog interactions was not executed in this session and remains **UNVERIFIED** at the live compositor level (verified via `gpui_kit::TestAppContext` visual/bounds/keystroke simulation).

---

## 4. Independent Review & Remaining High Findings

- **Independent Review Verdict:** All 3 Wave 3 findings (`AUDIT-008`, `AUDIT-009`, `AUDIT-010`) are **APPROVED**.
- **Remaining Critical Findings:** **0**.
- **Remaining High Findings (8):** `AUDIT-014` (`gpui-fast-wgpu` OpenGL `RENDER_ATTACHMENT`), `AUDIT-016` (batch removal $O(M \cdot N)$ + $4M$ sync `unlink`s), `AUDIT-017`–`AUDIT-019` (testing gaps), `AUDIT-020`–`AUDIT-022` (architecture).
