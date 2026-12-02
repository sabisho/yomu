# Yomu patches to `gpui-component` 0.12.0

The source in this directory is based on the official crates.io `gpui-component` 0.12.0
archive. Only `src/scroll/scrollable.rs` differs from upstream; the `PopupMenu` debug
selector (`"custom-menu-content"`) is already included in upstream 0.11.0+.

## Required local additions

### `src/scroll/scrollable.rs`

- `Scrollable::track_scroll(&ScrollHandle)` lets the caller use the same handle for the
  scrollable viewport, its `Scrollbar`, and Yomu's programmatic scroll/momentum controller.
- `Scrollable::scroll_wheel(bool)` forwards to `ScrollBounce::scroll_wheel` so Yomu's
  Linux/Windows `PlatformScrollController` receives raw wheel events.
