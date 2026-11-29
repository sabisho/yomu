# Phase 4: Resource Management & Lifecycle Safety — Implementation Report

**Status:** Completed  
**Scope:** Retained global references, worker cancellation on drop, legacy cover & cache cleanup, archive handle eviction, and theme-watcher / shutdown lifecycle.

---

## 1. Resource-Lifecycle Issues Investigated & Root Causes

### Batch 1 — Memory Ownership & Retained References
1. **Strong `Entity<Yomu>` retained in global `cx.on_action` closures (`src/main.rs`)**
   - *Root Cause:* `yomu_view: Rc<RefCell<Option<Entity<Yomu>>>>` stored a strong `Entity<Yomu>` inside global `ToggleSidebar` and `Quit` action handlers and was never cleared on window close.
   - *Fix:* Switched `yomu_view` to `Rc<RefCell<Option<gpui_kit::WeakEntity<Yomu>>>>` (`view.downgrade()`), upgraded via `.and_then(|weak| weak.upgrade())` in action handlers, and cleared the slot in `cx.on_window_closed`.

### Batch 2 — Worker Shutdown & Cancellation
2. **`RarSession::drop` draining up to 32 queued prefetch tasks synchronously (`src/archive.rs`)**
   - *Root Cause:* `rar_worker_loop` looped `while let Ok(task) = receiver.recv()` without a session-level cancellation signal, so dropping `RarSession` on the UI thread (`cleanup_current_reader()`) blocked `handle.join()` until all queued tasks in the `sync_channel(32)` were processed.
   - *Fix:* Added `cancelled: Arc<AtomicBool>` to `RarSession`, checked it at the top of `rar_worker_loop` and inside the entry-skip loop, and set `self.cancelled.store(true, Ordering::Relaxed)` in `RarSession::drop` before dropping `sender` and joining.

### Batch 3 — Cache, Thumbnail & Temporary File Cleanup
3. **Migrated legacy covers retained indefinitely (`src/library.rs`)**
   - *Root Cause:* `DataDirs::migrate_legacy_covers` copied/hard-linked `covers/<id>.jpg` into `small`/`medium`/`large` subdirectories but never removed the legacy source file when `all_sized_exist` was true.
   - *Fix:* Removed the legacy `covers/<id>.jpg` file once all sized cover targets exist.
4. **`clear_all_data` updating `cover_size` synchronously before background deletion (`src/app/import.rs`)**
   - *Root Cause:* `clear_all_data` set `cover_size.cached_bytes = Some(0)` before `dirs.clear_covers()` ran on the background executor, masking errors and racing with size calculation.
   - *Fix:* Set `cover_size.scanning = true; cover_size.cached_bytes = None;` and updated `cached_bytes` / `error` when the background `dirs.clear_covers()` + `dirs.try_cache_size_bytes()` task completes.

### Batch 4 — Archive Handles & File-Resource Lifecycle
5. **Pooled ZIP `File` handles retained across book removal / clear-all (`src/archive.rs`, `src/app/actions.rs`, `src/app/import.rs`)**
   - *Root Cause:* `ARCHIVE_POOL` retains up to 8 open `File` descriptors for the process lifetime, which can keep deleted/removed archive files open (especially on Windows).
   - *Fix:* Added `archive::evict_archive_pool(path)` and `archive::clear_archive_pool()`, calling `evict_archive_pool` on book removal in `remove_books_domain` and `clear_archive_pool` in `clear_all_data`.

### Batch 5 — Timers, Subscriptions & Shutdown
6. **Theme watcher exiting on cancelled quit & advancing `last_hash` on parse error (`src/app/state.rs`, `src/app/theme_controller.rs`)**
   - *Root Cause:* `watch_custom_theme_file` broke out of its loop whenever `this.is_quitting` was true (permanently stopping if `ForceQuit` was cancelled), and updated `last_hash = next_hash` even when `reload_custom_themes` failed to parse the file.
   - *Fix:* Kept the watcher alive while `Yomu` exists (skipping checks while `is_quitting` is true and breaking only when `WeakEntity` fails to upgrade), and had `reload_custom_themes` return `bool` so `last_hash` is only updated on successful reload.

---

## 2. Files Modified
- [src/main.rs](file:///home/sabisho/Projects/yomu/src/main.rs)
- [src/archive.rs](file:///home/sabisho/Projects/yomu/src/archive.rs)
- [src/library.rs](file:///home/sabisho/Projects/yomu/src/library.rs)
- [src/app/import.rs](file:///home/sabisho/Projects/yomu/src/app/import.rs)
- [src/app/actions.rs](file:///home/sabisho/Projects/yomu/src/app/actions.rs)
- [src/app/state.rs](file:///home/sabisho/Projects/yomu/src/app/state.rs)
- [src/app/theme_controller.rs](file:///home/sabisho/Projects/yomu/src/app/theme_controller.rs)

---

## 3. Checks & Targeted Tests
- `devenv shell cargo fmt --all -- --check` — verified
- `devenv shell cargo clippy --all-targets --all-features -- -D warnings` — verified
- `devenv shell cargo test --lib -- archive::tests library::tests` — verified (`evict_archive_pool` assertion added)

---

## 4. Remaining Risks & Deferred Work
- `import_paths` 16 ms `std::sync::mpsc` polling loop (`src/app/import.rs`) remains deferred (requires async channel or GPUI future).
- `RESIZER` thread-local buffer in `src/imaging.rs` intentionally retains peak scratch capacity per background thread for reuse; requires final memory profiling to confirm acceptable RSS plateau.
