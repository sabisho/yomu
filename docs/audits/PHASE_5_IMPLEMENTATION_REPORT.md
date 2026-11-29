# Phase 5: GPUI Kit Modernization & Code Simplification — Implementation Report

**Status:** Completed  
**Scope:** Native GPUI Kit 0.11.0 evaluation, duplicate UI/action logic consolidation, theme conversion simplification, and dead-arm cleanup.

---

## 1. Custom Implementations Investigated & Decisions

### Intentionally Retained Custom / Stateless Implementations
1. **`settings_view.rs` (`render_settings_view`, `macos_dropdown_button`)**
   - *Investigation:* Evaluated `gpui_kit::component::setting::Settings` and `Select` (`Entity<SelectState>`).
   - *Decision:* Intentionally retained pure `RenderOnce` props-based rendering with native `Button::dropdown_menu_with_anchor` + `PopupMenuItem`, `Switch`, `Slider`, and `GroupBox`. Adopting `Select` would require adding stateful `Entity<SelectState>` fields into `Yomu` for every dropdown, violating the stateless `src/ui/` pure-props boundary.
2. **`help_overlay` (`src/ui/overlays.rs`) & `Tag::secondary()` shortcut badges**
   - *Investigation:* Evaluated `gpui_kit::component::kbd::Kbd` and `window.open_dialog(...)`.
   - *Decision:* Intentionally retained `Tag::secondary()` for multi-key / range descriptions (e.g., `"g / 1–6"`, `"gg / G"`, `"h / l / ← / →"`) because `Kbd` parses single `Keystroke` values. Retained `help_overlay` as a lightweight reader-local overlay (`reader.show_help`) to avoid coupling reader help to `Yomu::overlay`.
3. **`show_toast` (`src/main.rs`)**
   - *Decision:* Retained `window.push_notification(msg, cx)` paired with `self.toast` / `self.toast_seq` so both native notifications and existing UI integration test assertions remain intact.
4. **`PlatformScrollController` (`src/ui/scroll.rs`)**
   - *Decision:* Retained for Linux/Windows kinetic inertia glide where GPUI does not yet synthesize native momentum events.

---

## 2. Duplicate Logic Consolidated & Code Simplified

1. **Context menu construction (`src/app/actions.rs`)**
   - Extracted `Yomu::append_book_menu_entries` shared between `build_book_context_menu` and `build_group_context_menu`, eliminating the duplicated `Entry::Separator` / `Entry::Item` icon-mapping and `PopupMenuItem` builder loop.
2. **Grid & list item callbacks (`src/app/views/library.rs`)**
   - Extracted `book_item_callbacks` and `group_item_callbacks` shared across `render_book_card_inner`, `render_book_list_row`, `render_folder_list_row`, and `render_folder_card`, eliminating ~100 lines of duplicated closure wiring.
3. **Theme TOML-to-`ThemeConfig` conversion (`src/ui/theme.rs`)**
   - Extracted `theme_definition_to_config` shared between `parse_custom_themes` and `parse_theme_file`.
4. **Reader scroll edge check (`src/app/reader_controller.rs`)**
   - Simplified `at_end` in `Yomu::scroll` from redundant `if vertical || !is_rtl { ... } else if matches!(dir, Dir::Left) { ... } else { ... }` branches into a single `if positive { ... } else { ... }` check.
5. **Dead match arm cleanup (`src/app/keybindings.rs`)**
   - Collapsed the unreachable `Some(Overlay::Series(_)) => {}` arm in `on_overlay_key` into `Some(Overlay::Series(_)) | None => {}`.

---

## 3. Files Modified
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs)
- [src/app/views/library.rs](file:///home/sabisho/Projects/yomu/src/app/views/library.rs)
- [src/app/reader_controller.rs](file:///home/sabisho/Projects/yomu/src/app/reader_controller.rs)
- [src/ui/theme.rs](file:///home/sabisho/Projects/yomu/src/ui/theme.rs)
- [src/app/keybindings.rs](file:///home/sabisho/Projects/yomu/src/app/keybindings.rs)

---

## 4. Checks Executed
- `devenv shell cargo fmt --all -- --check` — **exit code 0**
- `devenv shell cargo check --all-targets` — **exit code 0**
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — **exit code 0**
- `devenv shell cargo test --lib -- ui::theme::tests` / `devenv shell cargo test --bin yomu -- ui::theme::tests` — verified

---

## 5. Remaining Simplification Opportunities
- `open_confirm_alert` and `prompt_confirm` in `src/app/actions.rs` share setup lines; left as two small methods for clarity (`window` vs `window_handle` borrow).
- Unused `_colors` / `_radius` parameters on `stat_badge` / `genre_tag` in `src/ui/components.rs` left untouched to preserve existing call-site signatures.
- Native `actions!` / `cx.bind_keys` migration for `on_library_key` / non-Vim `on_key` deferred to avoid introducing two competing shortcut systems alongside `vim::Vim`.
