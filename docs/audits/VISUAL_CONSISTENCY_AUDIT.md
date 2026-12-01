# Yomu — Visual Consistency & Settings Audit (Phase G)

**Date:** 2026-12-01  
**Audited Files:** [`src/ui/components.rs`](file:///home/sabisho/Projects/yomu/src/ui/components.rs), [`src/ui/settings_view.rs`](file:///home/sabisho/Projects/yomu/src/ui/settings_view.rs), [`src/ui/overlays.rs`](file:///home/sabisho/Projects/yomu/src/ui/overlays.rs), [`src/ui/details.rs`](file:///home/sabisho/Projects/yomu/src/ui/details.rs), [`src/ui/toolbar.rs`](file:///home/sabisho/Projects/yomu/src/ui/toolbar.rs), [`src/ui/theme.rs`](file:///home/sabisho/Projects/yomu/src/ui/theme.rs)

---

## 1. Design System, Tokens & GPUI Kit 0.11.0 Consistency

- **Sizing & Iconography (`src/ui/components.rs`):** Standardized height scale (`CONTROL_HEIGHT_TOOLBAR = 28px`, `CONTROL_HEIGHT_ACTION = 32px`, `CONTROL_HEIGHT_PRIMARY = 36px`, `TOOLBAR_HEIGHT = 52px`), icon scale (`14px` compact, `16px` standard, `20px` large), and `button_radius` clamping. **Already acceptable.**
- **Theme & Light/Dark Appearance (`src/ui/theme.rs`):** Built-in Gruvbox/Catppuccin palettes + custom `themes.toml` hot-reload mapped into semantic `UiColors`. **Already acceptable.**
- **Native GPUI Kit Coverage:** Uses `Button`, `DropdownMenu`, `PopupMenuItem`, `Input`, `Switch`, `Checkbox`, `Kbd`, `Sidebar`, `StatusBar`, `TabBar`, `DescriptionList`, `Empty`, `GroupBox`, `Separator`, `Table`, `Tag`, `Progress`, `Spinner`, `Dialog`, `AlertDialog`, and `EffectTransition`. **Already acceptable.**

---

## 2. Settings Organization Audit (`src/ui/settings_view.rs`)

- Six clear tabs (`General`, `Appearance`, `Reader`, `Shortcuts`, `Advanced`, `About`).
- `General` and `Reader` expose user-meaningful controls without leaking internal cache/GPU implementation details (no raw tier numbers, no allocator toggles, no dead `disable_animations` toggle).
- `Advanced` cleanly groups `Cover Image Cache` (disk size + `Clear Cache`), `Reset Settings`, and `Reset All Data` (explicitly noting source comic files are never touched). **Already acceptable.**

---

## 3. Confirmed Visual Consistency Issues

### Issue V1 [Visual Consistency]: Keycap Component Mismatch (`Tag` vs `Kbd`) in Help Overlay
- **Current Behavior:** `src/ui/overlays.rs:261` renders shortcut keys in `help_dialog_content` using `Tag::secondary().child(k)`, whereas `src/ui/settings_view.rs` uses native `gpui_kit::component::kbd::Kbd`.
- **Problem:** Keyboard shortcuts look visually different between Settings -> Shortcuts (`Kbd`) and Reader -> `?` Help (`Tag::secondary()`).
- **Recommendation:** Render keycaps in `help_dialog_content` with `Kbd` (parsing keystroke tokens or using consistent `Kbd` styling).

### Issue V2 [Visual Consistency]: Redundant Back Navigation in `Details` Screen
- **Current Behavior:** `src/ui/details.rs:99-107` renders an in-page `"Back to Library"` button at top-left, while `MainToolbar` (`src/ui/toolbar.rs:102-112`) also renders `group-back` when `can_go_back` is true.
- **Problem:** Two back buttons appear stacked on the left side of the Details screen.
- **Recommendation:** Either rely on `MainToolbar`'s `group-back` button consistently or suppress `group-back` while `MainView::Details` shows its own header back button.
