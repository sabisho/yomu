# Phase 8 — Linux-First UX, Accessibility & Cross-Platform Readiness Audit

**Date:** 2026-11-27  
**Environment:** NixOS Linux `7.3.5` (`x86_64`), Wayland (`wayland-0`), `gpui-kit 0.11.0`, `gpui-fast 0.1.19`.  
**Scope:** Reader UX, Library UX, Settings & Dialogs, Accessibility, Linux Wayland/X11 behavior, and macOS/Windows code-level portability.

---

## 1. Reader Experience Audit

- **Navigation & Vim Mode:** `src/app/keybindings.rs` and `src/vim.rs` support Arrows, Space/Shift+Space, PgUp/PgDn, Home/End, `Tab` (cycle fit), `v` (continuous), `w` (webcomics), `d` (double page), `s` (spread override), `f`/`F11` (fullscreen), `i` (HUD), `0`/`+`/`-` (zoom), and full Vim counts/marks (`gg`, `G`, `[N]G`, `m[a]`, `'[a]`, `''`, `zt`/`zz`/`zb`, `zi`/`zo`).
- **Continuous & Dual-Page Modes:** Layout geometry, `ContinuousLayoutCache`, `SpreadPlan` (auto aspect-ratio + manual overrides), and LTR/RTL travel all work consistently.
- **Loading & Error States:** Reader displays native `Spinner` while loading and scoped per-page `reader_page_error` in continuous mode so one failed page does not obscure others.
- **Focus & Resizing:** Window resize clamps scroll offsets (`Reader::settle`) and preserves zoom anchor.

---

## 2. Library Experience Audit

- **Import Workflows:** Toolbar/Sidebar `Import` dropdown and empty-state CTAs cleanly separate `Import Files…` (`FilePlus`) and `Import Folder…` (`FolderPlus`).
- **Grouping, Search & Sorting:** `directory_groups` groups by manual `series` or parent folder; search supports `Ctrl+K` / `Ctrl+F` / `/` with `.cleanable(true)` and `Esc` two-step clear->deactivate with focus restoration; sort menu supports Title, Date Added, Last Read, Progress, and Default.
- **Selection & Deletion:** Multi-select (`Ctrl+Click`, `Shift+Click`, `Ctrl+A`, `Esc`, `Delete`) uses native `Checkbox` (`.checked()`, `.indeterminate()`) and in-place selection toolbar. Removing books never deletes files from disk.

---

## 3. Settings & Dialogs Audit

- **Focus & Dismissal:** `ConfirmDialog`, `PropertiesDialog`, `SeriesDialog`, and `Settings` modal dismiss cleanly via `Esc`, `Enter`/`y` (confirm), and `close_overlay_window` (restoring `self.focus_handle` or returning to Settings).
- **Notifications:** `window.push_notification(msg, cx)` displays native GPUI Kit notifications when `Root` is mounted.
- **Confirmed UX Gap (Medium — `src/app/keybindings.rs:48-52`):**
  - `Overlay::Settings` supports `Esc`, `q`, and `Ctrl+,` to close, **but lacks keyboard tab switching** (`up`/`down`/`j`/`k` or `1`–`6`), requiring mouse clicks to switch between the 6 Settings tabs.

---

## 4. Accessibility Audit

- **Labels:** All toolbar buttons, sidebar buttons, reader header/turner controls, empty-state import buttons, and Settings `Switch` controls have `.accessibility_label(...)`.
- **Tab-Stop Discipline:** Card/row visual selection `Checkbox`es use `.tab_stop(false)` so keyboard tab order is not flooded by hundreds of grid items.
- **Confirmed Accessibility Gaps (Medium — `src/ui/details.rs:230`, `src/ui/continue_reading.rs:272`):**
  - `details-more-menu-btn` (`src/ui/details.rs`) and `hero-more-btn` (`src/ui/continue_reading.rs`) are icon-only `IconName::Ellipsis` buttons with `.tooltip("More options")` but **no `.accessibility_label("More options")`**.

---

## 5. Linux Platform Behavior Audit

- **Wayland-First Configuration:** `Cargo.toml` sets `default = []` and `gpui-kit = { version = "=0.11.0", default-features = false, features = ["component", "assets", "gpui-fast"] }`, enabling Wayland by default with `x11rb` absent and zero direct X11 shared library linkage (`ldd target/release/yomu`).
- **Window Decorations & App ID:** `src/main.rs:1015-1017` sets `app_id: Some("yomu".into())` (for Niri/Hyprland/Sway window rules) and `WindowDecorations::Server`, while `src/app/views/shell.rs:77` dynamically checks `window.window_decorations()` to show client-side window controls only if the compositor forces `Decorations::Client`.
- **Desktop Integration (`src/app/desktop.rs`):** `--install-desktop` installs `yomu.desktop` and hicolor icons into `$XDG_DATA_HOME`.
- **Momentum Scrolling (`src/ui/scroll.rs`):** Retains `PlatformScrollController` kinetic glide fallback on Linux/Windows because `gpui-fast 0.1.19` does not synthesize post-lift trackpad inertial `ScrollEvent`s on non-macOS backends.

---

## 6. Cross-Platform Readiness Audit (macOS & Windows Code-Level Review)

- **Global Allocator (`src/main.rs:5`, `src/app/reader_controller.rs:1576`):** `tikv-jemallocator` and `jemalloc_purge` are strictly gated to `cfg(all(target_os = "linux", target_env = "gnu"))`; macOS and Windows retain native system allocators.
- **Adaptive Memory Budget (`src/pagecache.rs:408`):** `/proc/meminfo` parsing is gated to `cfg(target_os = "linux")`; macOS and Windows cleanly fall back to `BUDGET_BYTES` (1.0 GiB).
- **Atomic Persistence (`src/library.rs`):** Parent-directory `sync_all` is gated to `cfg(unix)`; `atomic_replace_with_retry` handles Windows `ERROR_ACCESS_DENIED` (5), `ERROR_SHARING_VIOLATION` (32), and `ERROR_LOCK_VIOLATION` (33).
- **Platform Shortcuts & Chrome (`src/ui/components.rs`, `src/ui/sidebar.rs`, `src/ui/toolbar.rs`, `src/app/keybindings.rs`):** `⌘` vs `Ctrl+`, `pl(px(80.))` traffic-light clearance, `appears_transparent`, and `mods.platform` are properly gated behind `cfg!(target_os = "macos")`.
- **Desktop Integration (`src/app/desktop.rs`):** `--install-desktop` is gated to `cfg(target_os = "linux")` with graceful non-Linux bail.
- **Unverified Platforms:** Physical macOS and Windows builds/runtime testing were not executed on this Linux-only host.

---

## 7. Prioritized Stage B Recommendations

1. **Keyboard Tab Navigation in Settings (`src/app/keybindings.rs`):** Support `up`/`k`, `down`/`j`, and `1`–`6` in `on_overlay_key` for `Overlay::Settings`.
2. **Missing Accessibility Labels (`src/ui/details.rs`, `src/ui/continue_reading.rs`):** Add `.accessibility_label("More options")` to `details-more-menu-btn` and `hero-more-btn`.
