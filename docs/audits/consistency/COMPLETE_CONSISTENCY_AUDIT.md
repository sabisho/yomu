# Yomu — Complete Codebase Consistency & Native GPUI Kit Audit

**Audit Date:** 2026-11-30  
**Repository:** `/home/sabisho/Projects/yomu`  
**Toolkit Verified (`Cargo.lock`):** `gpui-kit = "0.11.0"`, `gpui-component = "0.11.0"` (vendored), `gpui-base = "0.11.0"`, `gpui-kit-assets = "0.11.0"`, `gpui-fast = "0.1.19"`, `gpui-pre = "0.3.14"`.  
**Mode:** Investigation and reporting ONLY (zero application source files modified).

---

## Executive Summary

Yomu's architecture is clean, safe (`#![forbid(unsafe_code)]`), and already leverages **GPUI Kit 0.11.0** extensively across navigation, toolbars, lists, forms, dialogs, and notifications. The core reader canvas, momentum scroll adapter (`PlatformScrollController`), bounded cover cache (`BoundedCoverCache`), and comic poster tiles are genuinely justified custom implementations.

The primary consistency gaps are concentrated in:
1. **Scrolling divergence** between main-pane views (`PlatformScrollController`), the Settings modal (`scroll_wheel(false)` outside `main-view-content`), and Sidebar Collections (`ScrollBounce` without `scroll_wheel(false)`).
2. **Design-system hardcoding** in Settings (`px(8.)`, `px(6.)`, `radius_lg`) and Details (`.border_1()`).
3. **One remaining custom modal scrim** (`help_overlay`) that should use native `window.open_dialog`.
4. **Targeted logic duplications** (library group+search filtering, subtitle formatting, async cover-size scan, shortcut tables, spread-override cycling).
5. **Dual state / dead fields** (`MainView::Settings` vs `Overlay::Settings`, `Yomu::toast`, `Yomu::importing_title`, `menu::Item::danger`).

---

## Audit Reports Index

1. [COMPONENT_INVENTORY.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/COMPONENT_INVENTORY.md) — Complete inventory of UI components, entry points, and classifications.
2. [BEHAVIOUR_CONSISTENCY_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/BEHAVIOUR_CONSISTENCY_AUDIT.md) — Scrolling, buttons, dropdowns, dialogs, shortcuts, and selection behaviour.
3. [DESIGN_SYSTEM_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/DESIGN_SYSTEM_AUDIT.md) — Radii, borders, spacing, typography, color tokens, and button dimensions.
4. [GPUI_NATIVE_COMPLIANCE_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/GPUI_NATIVE_COMPLIANCE_AUDIT.md) — GPUI Kit 0.11.0 compliance classification (`NATIVE`, `REPLACE`, `WRAPPER`, `CUSTOM`, `REVIEW`).
5. [LOGIC_DUPLICATION_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/LOGIC_DUPLICATION_AUDIT.md) — Semantic logic duplications across core, UI, and app layers.
6. [ARCHITECTURE_CONSISTENCY_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/ARCHITECTURE_CONSISTENCY_AUDIT.md) — State ownership, UI-thread I/O, dead state, and invariants.
7. [SCREEN_BY_SCREEN_AUDIT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/SCREEN_BY_SCREEN_AUDIT.md) — Per-screen findings for Shell, Library, Continue Reading, Details, Reader, and Settings.
8. [CONSOLIDATION_IMPLEMENTATION_PLAN.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/CONSOLIDATION_IMPLEMENTATION_PLAN.md) — Phased remediation roadmap with acceptance criteria.
9. [PHASE_1_IMPLEMENTATION_REPORT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/PHASE_1_IMPLEMENTATION_REPORT.md) — Phase 1 implementation report.
10. [PHASE_2_IMPLEMENTATION_REPORT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/PHASE_2_IMPLEMENTATION_REPORT.md) — Phase 2 implementation report.
11. [PHASE_3_IMPLEMENTATION_REPORT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/PHASE_3_IMPLEMENTATION_REPORT.md) — Phase 3 implementation report.
13. [PHASE_4_FINAL_VERIFICATION_REPORT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/PHASE_4_FINAL_VERIFICATION_REPORT.md) — Phase 4 final cross-application verification report.
14. [PHASE_5_IMPLEMENTATION_REPORT.md](file:///home/sabisho/Projects/yomu/docs/audits/consistency/PHASE_5_IMPLEMENTATION_REPORT.md) — Phase 5 final consistency cleanup report.

---

## Master Findings Summary

| ID | Severity | Category | Summary | Primary Location(s) |
|---|---|---|---|---|
| `BEH-01` | **High** | Behaviour / Scrolling | **RESOLVED (Phase 1):** Settings modal & Sidebar Collections now use `PlatformScrollController` + `.scroll_wheel(false)` | `src/main.rs`, `src/app/views/shell.rs`, `src/app/state.rs` |
| `DES-01` | **High** | Design System | **RESOLVED (Phase 2):** Settings uses `radius_px()` and `button_radius(...)` across cards, dropdowns, Advanced buttons, and About logo | `src/ui/settings_view.rs`, `src/app/views/settings.rs` |
| `NAT-01` | **High** | Native Compliance | **RESOLVED (Phase 2):** `help_overlay` migrated to native `window.open_dialog` (`Overlay::Help` + `help_dialog_content`) | `src/ui/overlays.rs`, `src/app/actions.rs`, `src/app/keybindings.rs` |
| `DUP-02` | **High** | Logic Duplication | **RESOLVED (Phase 3):** Extracted `Yomu::filtered_books_in_current_view` shared by `current_view_order_shared` and `render_all_manga_view` | `src/main.rs`, `src/app/views/library.rs` |
| `ARCH-01` | **High** | Architecture | **DOCUMENTED (Phase 1 & 5):** `PropertiesDialog` payload removed; `Yomu::overlay` mirror preserved & documented for synchronous `on_overlay_key` routing | `src/ui/overlays.rs`, `src/app/state.rs`, `src/app/actions.rs` |
| `ARCH-02` | **High** | Architecture | **RESOLVED (Phase 1):** Removed dead `MainView::Settings`; `Overlay::Settings` is the single source of truth | `src/ui/sidebar.rs`, `src/app/views/shell.rs`, `src/app/state.rs`, `src/app/keybindings.rs` |
| `BEH-02` | Medium | Behaviour / Scrolling | **RESOLVED (Phase 1):** `check_stillness_timeout` guarded by `is_awaiting_release()`; `collections_scroll_controller` separated | `src/main.rs`, `src/app/state.rs` |
| `BEH-03` | Medium | Behaviour / Shortcuts | **RESOLVED (Phase 5):** `page_turn_tooltips` adapts to `vim_mode` & RTL; `reader-fullscreen-toggle` shows `(F or F11)`; shortcut lists unified | `src/ui/reader.rs`, `src/ui/overlays.rs`, `src/ui/settings_view.rs` |
| `BEH-04` | Medium | Behaviour / Buttons | **PARTIAL (Phase 2):** Aligned `reader_header`, `collections-sort-btn`, `lateral_turners`, and CTAs with `CONTROL_HEIGHT_*` & `button_radius` | `src/ui/reader.rs`, `src/ui/sidebar.rs`, `src/ui/continue_reading.rs`, `src/ui/details.rs` |
| `BEH-05` | Medium | Behaviour / Dialogs | **RESOLVED (Phase 2):** `help_overlay` migrated to native `Dialog` with consistent backdrop, focus restoration, and `Esc`/`?`/`q` dismissal | `src/app/actions.rs`, `src/app/keybindings.rs` |
| `DES-02` | Medium | Design System | **RESOLVED (Phase 2):** Manga Details respects `border_px` (`BorderSize`) on cover and metadata cards | `src/ui/details.rs`, `src/app/views/details.rs` |
| `DES-03` | Medium | Design System | **REVIEWED (Phase 2):** `Kbd` used for single keystrokes (`toolbar.rs`); `Tag::secondary` retained for multi-key prose (`overlays.rs`, `settings_view.rs`) | `src/ui/toolbar.rs`, `src/ui/overlays.rs`, `src/ui/settings_view.rs` |
| `NAT-05` | Medium | Native Compliance | **RESOLVED (Phase 1):** `ScrollBounce::scroll_wheel(false)` now consistent across all `PlatformScrollController`-managed containers | `src/app/views/shell.rs`, `src/app/views/library.rs` |
| `DUP-01` | Medium | Logic Duplication | **RESOLVED (Phase 3):** Extracted subtitle/badge formatting helpers in `src/ui/library_view.rs` (including `"1 volume"` singularization) | `src/ui/library_view.rs` |
| `DUP-03` | Medium | Logic Duplication | **RESOLVED (Phase 3):** Consolidated async cover-size scan into `Yomu::spawn_cover_size_task` | `src/app/state.rs`, `src/app/import.rs` |
| `DUP-04` | Medium | Logic Duplication | **RESOLVED (Phase 3):** Extracted `Yomu::advance_debounce` shared by `save_library_debounced` and `save_progress_debounced` | `src/app/persistence.rs` |
| `DUP-05` | Medium | Logic Duplication | **RESOLVED (Phase 3):** Added `PageSpreadOverride::next` in `src/library.rs` and updated `keybindings.rs` | `src/library.rs`, `src/app/keybindings.rs` |
| `DUP-07` | Medium | Logic Duplication | **RESOLVED (Phase 3):** Extracted `app_shortcuts(vim_mode)` in `src/ui/overlays.rs` for `render_tab_shortcuts` | `src/ui/overlays.rs`, `src/ui/settings_view.rs` |
| `ARCH-03` | Medium | Architecture | **RESOLVED (Phase 3):** Removed dead `theme_status` and `importing_title`; retained `toast` (test mirror) and `menu::Item::danger` (upstream `PopupMenuItem` limitation) | `src/app/state.rs`, `src/app/import.rs`, `src/app/theme_controller.rs` |
| `ARCH-04` | Medium | Architecture | **RESOLVED (Phase 3):** Offloaded `path.exists()` in `RevealFile` and `build_book_context_menu` to `cx.background_executor()` via `missing_book_ids` cache | `src/app/actions.rs`, `src/app/state.rs` |
| `BEH-06`..`08` | Low | Behaviour | Dropdown `.scrollable(true)` only in Settings; context menu clears selection; `danger` ignored | `src/ui/settings_view.rs:259`, `src/app/actions.rs:48-51, 124-132` |
| `DES-04`..`07` | Low | Design System | **PARTIAL (Phase 2):** `collections-sort-btn` (`DES-04`) and `reader_header`/`lateral_turners`/CTAs (`DES-05`) aligned; `DES-06`/`DES-07` unchanged | `src/ui/sidebar.rs`, `src/ui/reader.rs`, `src/ui/theme.rs` |
| `NAT-02`..`04` | Low | Native Compliance | `Kbd` vs `Tag`, `macos_dropdown_button` vs `Select`, `render_settings_view` vs `setting::Settings` | `src/ui/settings_view.rs` |
| `DUP-06`, `DUP-08` | Low | Logic Duplication | **RESOLVED (Phase 3):** Consolidated mark-read/unread batch helpers (`actions.rs`) and `book.status()` (`details.rs`, `library_view.rs`) | `src/app/actions.rs`, `src/ui/details.rs`, `src/ui/library_view.rs` |
| `ARCH-05`, `ARCH-06` | Low | Architecture / Docs | **RESOLVED (Phase 1 & 5):** Removed duplicate guard, `save_seq = 0`, dead `"pdf"` check; updated `AGENTS.md` Section 4 to `0.11.0`/`0.1.19` | `src/main.rs`, `src/app/views/library.rs`, `src/ui/library_view.rs`, `AGENTS.md` |
