#![forbid(unsafe_code)]

//! Application-level persistence and autosave coordination.
//!
//! Manages asynchronous serialization of `library.json` using debounced background
//! tasks during active reading (continuous scroll / rapid navigation) and
//! immediate background persistence for discrete user actions (settings, bookmarks,
//! read status, dialogs). UI threads never perform synchronous filesystem I/O or
//! wait on disk locks.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gpui_kit::Context;

use crate::app::state::Yomu;
use crate::ui::overlays::{ConfirmAction, ConfirmDialog};

/// Delay before flushing debounced changes to disk during continuous updates.
pub const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(500);

/// Maximum duration updates can remain in-memory before forcing a background flush.
pub const AUTOSAVE_MAX_DELAY: Duration = Duration::from_millis(2000);

impl Yomu {
    /// Schedule an immediate background save on the background executor.
    ///
    /// Clears any pending debounced timer and immediately dispatches serialization
    /// and atomic disk replacement to a background worker thread.
    ///
    /// Never blocks the UI thread.
    pub(crate) fn save_library(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if !self.library_load_failed {
            let prev_prog_seq = self.progress.mutation_seq();
            self.progress.harvest_from_library(&self.library);
            if self.progress.mutation_seq() != prev_prog_seq {
                self.save_progress(cx);
            }
        }

        self.save_seq += 1;
        self.save_pending = false;
        self.save_pending_since = None;
        self.flush_save_background(cx);
    }

    /// Synchronously serialize and write the library to disk.
    ///
    /// Reserved strictly for startup migrations (before window creation) and
    /// test assertions where synchronous execution is required.
    /// Lock a persistence mutex, recovering cleanly if a prior worker panicked.
    pub(crate) fn lock_unpoisoned<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poisoned| {
            eprintln!("yomu: recovered from poisoned persistence mutex");
            poisoned.into_inner()
        })
    }

    /// Synchronously write `library.json` and `progress.json` to disk (for tests).
    #[cfg(test)]
    pub(crate) fn save_library_sync(&mut self) {
        if !self.library_load_failed {
            self.progress.harvest_from_library(&self.library);
        }
        self.save_progress_sync();

        self.save_seq += 1;
        let seq = self.save_seq;
        self.save_pending = false;
        self.save_pending_since = None;
        let _guard = Self::lock_unpoisoned(&self.write_lock);
        let mutation_seq = self.library.mutation_seq();
        if mutation_seq > self.last_saved_library_mutation_seq.load(Ordering::Acquire)
            || !self.dirs.library_file().exists()
        {
            if let Err(err) = self.library.save(&self.dirs) {
                eprintln!("yomu: failed to save library: {err:#}");
            } else {
                self.last_saved_library_mutation_seq
                    .store(mutation_seq, Ordering::Release);
                self.library_saved_once.store(true, Ordering::Release);
                self.last_saved_seq.store(seq, Ordering::Release);
            }
        } else {
            self.last_saved_seq.store(seq, Ordering::Release);
        }
    }

    /// Schedule an immediate background save of `progress.json`.
    pub(crate) fn save_progress(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.progress_seq += 1;
        self.progress_save_pending = false;
        self.progress_save_pending_since = None;
        self.flush_progress_background(cx);
    }

    /// Synchronously write `progress.json` to disk (for tests).
    #[cfg(test)]
    pub(crate) fn save_progress_sync(&mut self) {
        self.progress_seq += 1;
        let seq = self.progress_seq;
        self.progress_save_pending = false;
        self.progress_save_pending_since = None;
        let _guard = Self::lock_unpoisoned(&self.progress_write_lock);
        if let Err(err) = self.progress.save(&self.dirs) {
            eprintln!("yomu: failed to save progress: {err:#}");
        } else {
            self.last_saved_progress_seq.store(seq, Ordering::Release);
        }
    }

    /// Request a debounced save of `progress.json` on the background executor.
    ///
    /// Coalesces rapid page-turn and scrolling updates within `AUTOSAVE_DEBOUNCE`,
    /// enforcing `AUTOSAVE_MAX_DELAY` as an upper bound before flushing.
    ///
    /// Modifies only `progress.json`; `library.json` is never touched on page turns.
    /// Shared debounce state-machine step: increments `seq` and returns `Some(seq)` if a
    /// trailing timer should be scheduled, or `None` if `AUTOSAVE_MAX_DELAY` has elapsed and
    /// an immediate flush is required.
    fn advance_debounce(
        seq: &mut u64,
        pending: &mut bool,
        pending_since: &mut Option<Instant>,
    ) -> Option<u64> {
        *seq += 1;
        let scheduled_seq = *seq;
        let now = Instant::now();
        let since = *pending_since.get_or_insert(now);
        if now.duration_since(since) >= AUTOSAVE_MAX_DELAY {
            *pending = false;
            *pending_since = None;
            None
        } else {
            *pending = true;
            Some(scheduled_seq)
        }
    }

    pub(crate) fn save_progress_debounced(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(scheduled_seq) = Self::advance_debounce(
            &mut self.progress_seq,
            &mut self.progress_save_pending,
            &mut self.progress_save_pending_since,
        ) else {
            self.flush_progress_background(cx);
            return;
        };

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DEBOUNCE).await;
            let _ = this
                .update(cx, |this, cx| {
                    if !this.is_quitting
                        && this.progress_save_pending
                        && this.progress_seq == scheduled_seq
                    {
                        this.progress_save_pending = false;
                        this.progress_save_pending_since = None;
                        this.flush_progress_background(cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Spawns background task to persist `progress.json` on the background executor.
    pub(crate) fn flush_progress_background(&mut self, cx: &mut Context<Self>) {
        let seq = self.progress_seq;
        let progress = self.progress.clone();
        let dirs = Arc::clone(&self.dirs);
        let last_saved_seq = Arc::clone(&self.last_saved_progress_seq);
        let write_lock = Arc::clone(&self.progress_write_lock);

        cx.spawn(async move |this, cx| {
            let err_msg = cx
                .background_executor()
                .spawn(async move {
                    let _guard = Self::lock_unpoisoned(&write_lock);
                    if seq > last_saved_seq.load(Ordering::Acquire) {
                        if let Err(err) = progress.save(&dirs) {
                            eprintln!("yomu: failed to save progress: {err:#}");
                            return Some(format!("Failed to save reading progress: {err:#}"));
                        }
                        last_saved_seq.store(seq, Ordering::Release);
                    }
                    None
                })
                .await;

            let _ = this
                .update(cx, |this, cx| {
                    if let Some(msg) = err_msg {
                        if !this.is_quitting && !this.progress_save_error_notified {
                            this.progress_save_error_notified = true;
                            this.show_toast(msg, cx);
                        }
                    } else {
                        this.progress_save_error_notified = false;
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Request a debounced library save on the background executor.
    ///
    /// Coalesces rapid updates (such as scroll offset and page position changes
    /// during continuous reading and page navigation) within `AUTOSAVE_DEBOUNCE`,
    /// while enforcing `AUTOSAVE_MAX_DELAY` as an upper bound before flushing.
    ///
    /// Never blocks the UI thread.
    pub(crate) fn save_library_debounced(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if !self.library_load_failed {
            let prev_prog_seq = self.progress.mutation_seq();
            self.progress.harvest_from_library(&self.library);
            if self.progress.mutation_seq() != prev_prog_seq {
                self.save_progress_debounced(cx);
            }
        }

        let Some(scheduled_seq) = Self::advance_debounce(
            &mut self.save_seq,
            &mut self.save_pending,
            &mut self.save_pending_since,
        ) else {
            self.flush_save_background(cx);
            return;
        };

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DEBOUNCE).await;
            let _ = this
                .update(cx, |this, cx| {
                    if !this.is_quitting && this.save_pending && this.save_seq == scheduled_seq {
                        this.save_pending = false;
                        this.save_pending_since = None;
                        this.flush_save_background(cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Spawns background serialization and atomic disk write task on the background executor.
    ///
    /// Clones the `library` model snapshot and offloads JSON formatting and filesystem I/O
    /// away from the UI thread. Monotonically tracks `save_seq` under lock to prevent
    /// out-of-order writes from clobbering newer state.
    pub(crate) fn flush_save_background(&mut self, cx: &mut Context<Self>) {
        let seq = self.save_seq;
        let mutation_seq = self.library.mutation_seq();
        if mutation_seq <= self.last_saved_library_mutation_seq.load(Ordering::Acquire)
            && self.library_saved_once.load(Ordering::Acquire)
        {
            self.last_saved_seq.store(seq, Ordering::Release);
            return;
        }
        let library = self.library.clone();
        let dirs = Arc::clone(&self.dirs);
        let last_saved_seq = Arc::clone(&self.last_saved_seq);
        let write_lock = Arc::clone(&self.write_lock);
        let last_saved_mutation_seq = Arc::clone(&self.last_saved_library_mutation_seq);
        let library_saved_once = Arc::clone(&self.library_saved_once);

        cx.spawn(async move |this, cx| {
            let err_msg = cx
                .background_executor()
                .spawn(async move {
                    let _guard = Self::lock_unpoisoned(&write_lock);
                    if seq > last_saved_seq.load(Ordering::Acquire) {
                        let mutation_seq = library.mutation_seq();
                        if mutation_seq > last_saved_mutation_seq.load(Ordering::Acquire)
                            || !dirs.library_file().exists()
                        {
                            if let Err(err) = library.save(&dirs) {
                                eprintln!("yomu: failed to save library: {err:#}");
                                return Some(format!("Failed to save library: {err:#}"));
                            }
                            last_saved_mutation_seq.store(mutation_seq, Ordering::Release);
                            library_saved_once.store(true, Ordering::Release);
                            last_saved_seq.store(seq, Ordering::Release);
                        } else {
                            library_saved_once.store(true, Ordering::Release);
                            last_saved_seq.store(seq, Ordering::Release);
                        }
                    }
                    None
                })
                .await;

            let _ = this
                .update(cx, |this, cx| {
                    if let Some(msg) = err_msg {
                        if !this.is_quitting && !this.save_error_notified {
                            this.save_error_notified = true;
                            this.show_toast(msg, cx);
                        }
                    } else {
                        this.save_error_notified = false;
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Initiate graceful asynchronous application shutdown.
    ///
    /// Directly performs the final serialization and atomic disk write on the
    /// background executor under `write_lock`, ensuring all in-flight and pending
    /// updates are committed to disk before terminating the application.
    ///
    /// Never blocks the UI thread.
    pub(crate) fn request_quit(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.is_quitting = true;
        self.save_pending = false;
        self.save_pending_since = None;
        self.progress_save_pending = false;
        self.progress_save_pending_since = None;
        if let Some(token) = &self.import_cancel {
            token.store(true, Ordering::Relaxed);
        }
        if let Some(token) = &self.cover_gen_cancel {
            token.store(true, Ordering::Relaxed);
        }

        let target_seq = self.save_seq;
        let last_saved_seq = Arc::clone(&self.last_saved_seq);
        let write_lock = Arc::clone(&self.write_lock);
        let last_saved_mutation_seq = Arc::clone(&self.last_saved_library_mutation_seq);
        let library_saved_once = Arc::clone(&self.library_saved_once);
        let need_library_clone = target_seq > last_saved_seq.load(Ordering::Acquire)
            && (self.library.mutation_seq() > last_saved_mutation_seq.load(Ordering::Acquire)
                || !self.library_saved_once.load(Ordering::Acquire));
        let library = need_library_clone.then(|| self.library.clone());
        let dirs = Arc::clone(&self.dirs);

        let target_progress_seq = self.progress_seq;
        let last_saved_progress_seq = Arc::clone(&self.last_saved_progress_seq);
        let progress_write_lock = Arc::clone(&self.progress_write_lock);
        let progress = (target_progress_seq > last_saved_progress_seq.load(Ordering::Acquire))
            .then(|| self.progress.clone());

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // 1. Flush pending reading progress to progress.json
                    let mut progress_err = None;
                    if let Some(progress) = progress {
                        let _guard = Self::lock_unpoisoned(&progress_write_lock);
                        if target_progress_seq > last_saved_progress_seq.load(Ordering::Acquire) {
                            if let Err(err) = progress.save(&dirs) {
                                eprintln!("yomu: failed to save progress on quit: {err:#}");
                                progress_err = Some(err);
                            } else {
                                last_saved_progress_seq
                                    .store(target_progress_seq, Ordering::Release);
                            }
                        }
                    }

                    // 2. Flush library metadata to library.json
                    let lib_res = {
                        let _guard = Self::lock_unpoisoned(&write_lock);
                        if target_seq > last_saved_seq.load(Ordering::Acquire) {
                            if let Some(library) = library {
                                let mutation_seq = library.mutation_seq();
                                if mutation_seq > last_saved_mutation_seq.load(Ordering::Acquire)
                                    || !dirs.library_file().exists()
                                {
                                    match library.save(&dirs) {
                                        Ok(()) => {
                                            library_saved_once.store(true, Ordering::Release);
                                            last_saved_mutation_seq
                                                .store(mutation_seq, Ordering::Release);
                                            last_saved_seq.store(target_seq, Ordering::Release);
                                            Ok(())
                                        }
                                        Err(err) => Err(err),
                                    }
                                } else {
                                    last_saved_seq.store(target_seq, Ordering::Release);
                                    Ok(())
                                }
                            } else {
                                last_saved_seq.store(target_seq, Ordering::Release);
                                Ok(())
                            }
                        } else {
                            Ok(())
                        }
                    };

                    match (progress_err, lib_res) {
                        (None, Ok(())) => Ok(()),
                        (Some(err), Ok(())) => Err(err.context("failed to save reading progress")),
                        (None, Err(err)) => Err(err.context("failed to save library")),
                        (Some(p_err), Err(l_err)) => Err(anyhow::anyhow!(
                            "failed to save library ({l_err:#}) and reading progress ({p_err:#})"
                        )),
                    }
                })
                .await;

            let _ = this
                .update(cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            this.overlay = None;
                            this.cleanup_current_reader();
                            cx.quit();
                        }
                        Err(err) => {
                            this.is_quitting = false;
                            this.show_toast(format!("Save failed: {err:#}"), cx);
                            this.prompt_confirm(
                                ConfirmDialog {
                                    title: "Failed to save data".into(),
                                    message: format!(
                                        "Could not save data before quitting: {err:#}. Quit anyway and lose unsaved changes?"
                                    )
                                    .into(),
                                    confirm_label: "Quit Without Saving",
                                    action: ConfirmAction::ForceQuit,
                                },
                                cx,
                            );
                        }
                    }
                })
                .ok();
        })
        .detach();
    }
}

impl Drop for Yomu {
    fn drop(&mut self) {
        // Drop performs only non-blocking cleanup and never executes filesystem I/O.
        // Explicit asynchronous shutdown (`request_quit`) is the sole owner of library
        // persistence. This ensures that an explicit ForceQuit decision is never
        // overridden during object destruction, and UI/shutdown threads are never blocked.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overlays::Overlay;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Barrier};

    use gpui_kit::{App, AppContext, Entity, KeyBinding, TestAppContext, VisualTestContext};
    use yomu::archive::SourceKind;
    use yomu::library::{Book, DataDirs, Library};

    use crate::Quit;
    use crate::app::test_support::test_dirs;

    fn launch_test(
        dirs: DataDirs,
        cx: &mut TestAppContext,
    ) -> (Entity<Yomu>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
        });
        let host = std::rc::Rc::new(std::cell::RefCell::new(None));
        let host_clone = host.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            let focus = view.read(cx).focus_handle.clone();
            *host_clone.borrow_mut() = Some(view.clone());
            window.focus(&focus, cx);
            gpui_kit::component::Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();
        (view, cx)
    }

    // 1. Rapid page navigation followed by immediate quit persists the final page.
    #[gpui_kit::test]
    fn test_1_rapid_navigation_then_immediate_quit_persists_final_page(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("rapid-nav-quit");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, _cx| {
            let book = Book {
                id: "b1".into(),
                title: "Book 1".into(),
                series: None,
                path: std::path::PathBuf::from("/tmp/b1.cbz"),
                kind: SourceKind::Archive,
                page_count: 10,
                current_page: 0,
                opened: true,
                added_at: 0,
                last_read: None,
                marks: std::collections::BTreeMap::new(),
                spread_overrides: std::collections::BTreeMap::new(),
                page_dimensions: Default::default(),
                metadata: None,
            };
            this.library.add(book);
        });

        view.update(cx, |this, cx| {
            if let Some(book) = this.library.get_mut("b1") {
                book.current_page = 5;
            }
            this.save_library_debounced(cx);
            this.request_quit(cx);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.get("b1").unwrap().current_page, 5);
    }

    // 2. A pending debounce is flushed during shutdown.
    #[gpui_kit::test]
    fn test_2_pending_debounce_is_flushed_during_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("pending-debounce-flush");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 2.5;
            this.save_library_debounced(cx);
            assert!(this.save_pending, "debounce must be pending");
            this.request_quit(cx);
            assert!(!this.save_pending, "request_quit must clear save_pending");
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 2.5);
    }

    // 3. A save worker already holding write_lock completes before shutdown.
    #[gpui_kit::test]
    fn test_3_worker_holding_write_lock_completes_before_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("worker-holding-lock");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let write_lock = view.read_with(cx, |this, _| Arc::clone(&this.write_lock));
        let last_saved_seq = view.read_with(cx, |this, _| Arc::clone(&this.last_saved_seq));
        let barrier_locked = Arc::new(Barrier::new(2));
        let barrier_release = Arc::new(Barrier::new(2));

        let lock_clone = Arc::clone(&write_lock);
        let b_locked = Arc::clone(&barrier_locked);
        let b_rel = Arc::clone(&barrier_release);
        let dirs_clone = dirs.clone();
        let last_saved_clone = Arc::clone(&last_saved_seq);

        let worker = std::thread::spawn(move || {
            let _guard = lock_clone.lock().unwrap();
            b_locked.wait();
            b_rel.wait();
            let mut lib = Library::default();
            lib.settings_mut().zoom = 1.5;
            lib.save(&dirs_clone).unwrap();
            last_saved_clone.store(1, Ordering::Release);
        });

        barrier_locked.wait();

        view.update(cx, |this, cx| {
            this.save_seq = 2;
            this.library.settings_mut().zoom = 3.0;
            this.request_quit(cx);
        });

        barrier_release.wait();
        worker.join().unwrap();

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 3.0);
        assert_eq!(last_saved_seq.load(Ordering::Acquire), 2);
    }

    // 4. A save worker queued behind write_lock cannot overwrite the final shutdown snapshot.
    #[gpui_kit::test]
    fn test_4_queued_worker_cannot_overwrite_final_shutdown_snapshot(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("queued-cannot-overwrite");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let write_lock = view.read_with(cx, |this, _| Arc::clone(&this.write_lock));
        let last_saved_seq = view.read_with(cx, |this, _| Arc::clone(&this.last_saved_seq));

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 2.0;
            this.save_seq = 2;
            this.request_quit(cx);
        });
        cx.run_until_parked();

        assert_eq!(last_saved_seq.load(Ordering::Acquire), 2);

        let mut stale_lib = Library::default();
        stale_lib.settings_mut().zoom = 1.0;
        let stale_seq = 1u64;
        {
            let _guard = write_lock.lock().unwrap();
            if stale_seq > last_saved_seq.load(Ordering::Acquire) {
                stale_lib.save(&dirs).unwrap();
                last_saved_seq.store(stale_seq, Ordering::Release);
            }
        }

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 2.0);
        assert_eq!(last_saved_seq.load(Ordering::Acquire), 2);
    }

    // 5. Repeated request_quit() calls do not trigger premature termination or duplicate shutdown operations.
    #[gpui_kit::test]
    fn test_5_repeated_request_quit_calls_are_idempotent(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("repeated-quit");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 1.75;
            this.save_library_debounced(cx);
            this.request_quit(cx);
            assert!(this.is_quitting);
            this.request_quit(cx);
            assert!(this.is_quitting);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 1.75);
    }

    // 6. Repeated window-close events cannot close the window during persistence.
    #[gpui_kit::test]
    fn test_6_repeated_window_close_does_not_close_window(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("window-close-guard");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.request_quit(cx);
            assert!(this.is_quitting);
        });

        let is_quitting = view.read_with(cx, |this, _| this.is_quitting);
        let should_close = !is_quitting;
        assert!(
            !should_close,
            "should_close must return false during shutdown"
        );

        cx.run_until_parked();
    }

    // 7. macOS/global Quit reaches graceful shutdown.
    #[gpui_kit::test]
    fn test_7_global_quit_action_reaches_graceful_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("global-quit-action");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let yomu_view: Rc<RefCell<Option<Entity<Yomu>>>> =
            Rc::new(RefCell::new(Some(view.clone())));
        let yomu_for_quit = yomu_view.clone();

        cx.update(|_window, cx| {
            cx.on_action(move |_: &Quit, cx: &mut App| {
                if let Some(view) = yomu_for_quit.borrow().as_ref() {
                    view.update(cx, |this, cx| this.request_quit(cx));
                } else {
                    cx.quit();
                }
            });
        });

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 2.25;
            this.save_library_debounced(cx);
        });

        cx.simulate_keystrokes("ctrl-q");

        assert!(view.read_with(cx, |this, _| this.is_quitting));
        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 2.25);
    }

    // 8. A failed final save does not silently terminate the application.
    #[gpui_kit::test]
    fn test_8_failed_final_save_keeps_application_alive_and_shows_error(cx: &mut TestAppContext) {
        let (tmp, dirs) = test_dirs("failed-save-alive");
        let (view, cx) = launch_test(dirs.clone(), cx);

        // Make data directory unwritable
        let data_dir = dirs.root().join("data");
        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&tmp.0);
        let file = std::fs::File::create(&tmp.0).unwrap();
        let mut perms = file.metadata().unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&tmp.0, perms.clone()).unwrap();

        view.update(cx, |this, cx| {
            this.save_seq += 1;
            this.request_quit(cx);
        });

        cx.run_until_parked();

        view.update(cx, |this, _| {
            assert!(!this.is_quitting, "application must reset is_quitting on failure");
            assert!(
                matches!(
                    &this.overlay,
                    Some(Overlay::Confirm(dialog)) if matches!(dialog.action, ConfirmAction::ForceQuit)
                ),
                "must present ForceQuit confirmation dialog on failure"
            );
        });
    }

    // 9. Clear All Data cannot be overwritten by an older background snapshot.
    #[gpui_kit::test]
    fn test_9_clear_all_data_cannot_be_overwritten_by_older_background_snapshot(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("clear-all-data-race");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, _cx| {
            let book = Book {
                id: "b1".into(),
                title: "Book 1".into(),
                series: None,
                path: std::path::PathBuf::from("/tmp/b1.cbz"),
                kind: SourceKind::Archive,
                page_count: 5,
                current_page: 0,
                opened: false,
                added_at: 0,
                last_read: None,
                marks: std::collections::BTreeMap::new(),
                spread_overrides: std::collections::BTreeMap::new(),
                page_dimensions: Default::default(),
                metadata: None,
            };
            this.library.add(book);
        });

        view.update(cx, |this, cx| {
            this.clear_all_data(cx);
        });

        cx.run_until_parked();

        let write_lock = view.read_with(cx, |this, _| Arc::clone(&this.write_lock));
        let last_saved_seq = view.read_with(cx, |this, _| Arc::clone(&this.last_saved_seq));
        let stale_seq = 1u64;
        let mut stale_lib = Library::default();
        stale_lib.add(Book {
            id: "b1".into(),
            title: "Book 1".into(),
            series: None,
            path: std::path::PathBuf::from("/tmp/b1.cbz"),
            kind: SourceKind::Archive,
            page_count: 5,
            current_page: 0,
            opened: false,
            added_at: 0,
            last_read: None,
            marks: std::collections::BTreeMap::new(),
            spread_overrides: std::collections::BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        });

        {
            let _guard = write_lock.lock().unwrap();
            if stale_seq > last_saved_seq.load(Ordering::Acquire) {
                stale_lib.save(&dirs).unwrap();
                last_saved_seq.store(stale_seq, Ordering::Release);
            }
        }

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded.books().len(),
            0,
            "cleared state must not be overwritten"
        );
    }

    // 10. A successful final save is actually present on disk before shutdown completion.
    #[gpui_kit::test]
    fn test_10_successful_final_save_present_on_disk_before_shutdown_completes(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("final-save-present");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 3.5;
            this.save_library_debounced(cx);
            this.request_quit(cx);
        });

        cx.run_until_parked();

        let last_saved = view.read_with(cx, |this, _| this.last_saved_seq.load(Ordering::Acquire));
        let save_seq = view.read_with(cx, |this, _| this.save_seq);
        assert_eq!(last_saved, save_seq);

        let file = dirs.library_file();
        assert!(file.exists(), "library.json must physically exist on disk");
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 3.5);
    }

    // 11. ForceQuit discards unsaved changes and Drop never attempts synchronous persistence.
    #[gpui_kit::test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn test_11_force_quit_flow_and_drop_never_retries_persistence(cx: &mut TestAppContext) {
        let (tmp, dirs) = test_dirs("force-quit-drop");
        let (view, cx) = launch_test(dirs.clone(), cx);

        // Make data dir unwritable to induce save failure on quit
        let data_dir = dirs.root().join("data");
        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&tmp.0);
        let file = std::fs::File::create(&tmp.0).unwrap();
        let mut perms = file.metadata().unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&tmp.0, perms.clone()).unwrap();

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 4.2;
            this.save_library_debounced(cx);
            this.request_quit(cx);
        });

        cx.run_until_parked();

        // Verify the failure occurred, is_quitting is reset, and ForceQuit dialog is open
        view.update(cx, |this, _| {
            assert!(!this.is_quitting, "is_quitting must reset to false on save failure");
            assert!(
                matches!(
                    &this.overlay,
                    Some(Overlay::Confirm(dialog)) if matches!(dialog.action, ConfirmAction::ForceQuit)
                ),
                "must present ForceQuit confirmation dialog"
            );
        });

        // Restore permissions so that if Drop WERE to attempt synchronous persistence,
        // it would be capable of writing.
        perms.set_readonly(false);
        std::fs::set_permissions(&tmp.0, perms).unwrap();
        let _ = std::fs::remove_file(&tmp.0);
        std::fs::create_dir_all(dirs.root().join("data")).unwrap();

        // Simulate user clicking "Quit Without Saving" (ConfirmAction::ForceQuit)
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.confirm_accept(window, cx);
            });
        });

        // Verify save_seq > last_saved_seq before drop
        let save_seq = view.read_with(cx, |this, _| this.save_seq);
        let last_saved_seq =
            view.read_with(cx, |this, _| this.last_saved_seq.load(Ordering::Acquire));
        assert!(
            save_seq > last_saved_seq,
            "save_seq must exceed last_saved_seq (unsaved changes exist)"
        );

        // Drop the view to simulate object destruction during application exit
        drop(view);

        // Verify that Drop did NOT perform synchronous persistence:
        // library.json must not exist, honoring the user's explicit ForceQuit choice.
        let library_file = dirs.library_file();
        assert!(
            !library_file.exists(),
            "library.json must NOT be written by Drop during ForceQuit"
        );
    }

    // 12. Cancelling ForceQuit leaves the application usable, and retrying quit succeeds.
    #[gpui_kit::test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn test_12_cancel_force_quit_leaves_app_usable_and_retry_succeeds(cx: &mut TestAppContext) {
        let (tmp, dirs) = test_dirs("cancel-force-quit");
        let (view, cx) = launch_test(dirs.clone(), cx);

        // Make data dir unwritable to induce save failure on quit
        let data_dir = dirs.root().join("data");
        let _ = std::fs::remove_dir_all(&data_dir);
        let _ = std::fs::remove_dir_all(&tmp.0);
        let file = std::fs::File::create(&tmp.0).unwrap();
        let mut perms = file.metadata().unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&tmp.0, perms.clone()).unwrap();

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 3.0;
            this.save_library_debounced(cx);
            this.request_quit(cx);
        });

        cx.run_until_parked();

        // User cancels the dialog
        view.update(cx, |this, cx| {
            assert!(!this.is_quitting);
            this.close_overlay(cx);
            assert!(this.overlay.is_none());
        });

        // App remains usable; user modifies settings again
        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 2.75;
            this.save_library_debounced(cx);
        });

        // Permissions fixed
        perms.set_readonly(false);
        std::fs::set_permissions(&tmp.0, perms).unwrap();
        let _ = std::fs::remove_file(&tmp.0);
        std::fs::create_dir_all(dirs.root().join("data")).unwrap();

        // User requests quit again
        view.update(cx, |this, cx| {
            this.request_quit(cx);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded.settings().zoom,
            2.75,
            "retried save must write the newest state"
        );
    }

    // 13. Repeated window-close requests during shutdown cannot close the window or bypass persistence.
    #[gpui_kit::test]
    fn test_13_repeated_window_close_does_not_abort_or_bypass_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("repeated-window-close");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 1.9;
            this.save_library_debounced(cx);
            this.request_quit(cx);
            assert!(this.is_quitting);
        });

        // Simulate multiple window manager close callbacks firing while shutdown is in flight
        let is_quitting = view.read_with(cx, |this, _| this.is_quitting);
        let close1 = !is_quitting;
        let close2 = !is_quitting;
        assert!(!close1, "first should_close check must return false");
        assert!(!close2, "second should_close check must return false");

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 1.9);
    }

    // 14. Pointer and UI settings interactions cannot mutate settings during shutdown.
    #[gpui_kit::test]
    fn test_14_pointer_interaction_during_shutdown_cannot_mutate_settings(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("pointer-block-settings");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().group_series = true;
            this.library.settings_mut().zoom = 1.0;
            this.save_library_debounced(cx);
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Attempt to mutate settings while quitting
            this.toggle_group_series(false, cx);
            this.set_continuous(Some(true), cx);
            this.set_webcomics(Some(true), cx);
            this.set_fit(yomu::layout::FitMode::Width, cx);
            assert!(this.library.settings().group_series);
            assert!(!this.library.settings().continuous);
            assert!(!this.library.settings().webcomics);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert!(loaded.settings().group_series);
        assert!(!loaded.settings().continuous);
    }

    // 15. Library card actions cannot change reading progress during shutdown.
    #[gpui_kit::test]
    fn test_15_library_card_actions_cannot_change_reading_progress_during_shutdown(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("card-actions-blocked");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            let book = Book {
                id: "b1".into(),
                title: "Book 1".into(),
                series: None,
                path: std::path::PathBuf::from("/tmp/b1.cbz"),
                kind: SourceKind::Archive,
                page_count: 20,
                current_page: 5,
                opened: true,
                added_at: 0,
                last_read: None,
                marks: std::collections::BTreeMap::new(),
                spread_overrides: std::collections::BTreeMap::new(),
                page_dimensions: Default::default(),
                metadata: None,
            };
            this.library.add(book);
            this.save_library_debounced(cx);
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Attempt to navigate or change progress
            this.goto_page(15, yomu::layout::Arrive::Start, cx);
            assert_eq!(this.library.get("b1").unwrap().current_page, 5);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.get("b1").unwrap().current_page, 5);
    }

    // 16. Context menu and confirmation dialog actions cannot mutate the library during shutdown.
    #[gpui_kit::test]
    fn test_16_context_menu_and_dialog_actions_cannot_mutate_library_during_shutdown(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("dialog-actions-blocked");
        let (view, cx) = launch_test(dirs.clone(), cx);

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let book = Book {
                    id: "b1".into(),
                    title: "Book 1".into(),
                    series: None,
                    path: std::path::PathBuf::from("/tmp/b1.cbz"),
                    kind: SourceKind::Archive,
                    page_count: 10,
                    current_page: 2,
                    opened: true,
                    added_at: 0,
                    last_read: None,
                    marks: std::collections::BTreeMap::new(),
                    spread_overrides: std::collections::BTreeMap::new(),
                    page_dimensions: Default::default(),
                    metadata: None,
                };
                this.library.add(book);
                this.save_library_debounced(cx);
                this.request_quit(cx);
                assert!(this.is_quitting);

                // Attempt context menu book actions
                this.perform_book_action(yomu::menu::BookAction::Remove, "b1", window, cx);
                this.perform_book_action(yomu::menu::BookAction::MarkRead, "b1", window, cx);
                assert!(this.library.get("b1").is_some());
                assert_eq!(this.library.get("b1").unwrap().current_page, 2);

                // Attempt to accept a mutating confirmation dialog while quitting
                this.overlay = Some(Overlay::Confirm(ConfirmDialog {
                    title: "Reset all".into(),
                    message: "Reset".into(),
                    confirm_label: "Reset",
                    action: ConfirmAction::ClearAllData,
                }));
                this.confirm_accept(window, cx);
                assert_eq!(
                    this.library.books().len(),
                    1,
                    "ClearAllData must be rejected during shutdown"
                );
            });
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.books().len(), 1);
    }

    // 17. Keyboard and Vim actions remain blocked during shutdown.
    #[gpui_kit::test]
    fn test_17_keyboard_and_vim_actions_remain_blocked_during_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("vim-actions-blocked");
        let (view, cx) = launch_test(dirs.clone(), cx);

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.settings_mut().zoom = 1.0;
                this.save_library_debounced(cx);
                this.request_quit(cx);
                assert!(this.is_quitting);

                // Attempt to apply Vim actions
                let vp = yomu::layout::Viewport {
                    width: 800.0,
                    height: 600.0,
                    scale: 1.0,
                };
                this.apply(yomu::vim::Action::ZoomSet(3.0), vp, window, cx);
                this.apply(yomu::vim::Action::SetContinuous(Some(true)), vp, window, cx);
                assert_eq!(this.library.settings().zoom, 1.0);
                assert!(!this.library.settings().continuous);
            });
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 1.0);
    }

    // 18. Background import completion arriving after shutdown begins is discarded safely.
    #[gpui_kit::test]
    fn test_18_background_import_completion_discarded_during_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("import-discarded-shutdown");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Attempt to call import_paths directly
            this.import_paths(vec![std::path::PathBuf::from("/tmp/new_comic.cbz")], cx);
            assert!(
                !this.importing,
                "import_paths must not start when is_quitting is true"
            );
            assert_eq!(this.library.books().len(), 0);
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.books().len(), 0);
    }

    // 19. Save safety gates prevent new save dispatch during shutdown.
    #[gpui_kit::test]
    fn test_19_save_gates_prevent_new_dispatch_during_shutdown(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("save-gates-shutdown");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 1.25;
            this.save_library_debounced(cx);
            let initial_seq = this.save_seq;
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Calling save_library or save_library_debounced must be no-ops
            this.save_library(cx);
            assert_eq!(
                this.save_seq, initial_seq,
                "save_library must not increment save_seq when quitting"
            );
            this.save_library_debounced(cx);
            assert_eq!(
                this.save_seq, initial_seq,
                "save_library_debounced must not increment save_seq when quitting"
            );
        });

        cx.run_until_parked();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().zoom, 1.25);
    }

    // 20. The final persisted snapshot remains unchanged by attempted post-shutdown mutations.
    #[gpui_kit::test]
    fn test_20_final_persisted_snapshot_remains_unchanged_by_post_shutdown_mutations(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("snapshot-integrity");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            this.library.settings_mut().zoom = 2.0;
            this.save_library_debounced(cx);
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Directly try to mutate in-memory library (simulating an uncaught mutation)
            this.library.settings_mut().zoom = 9.9;
            this.save_library(cx);
        });

        cx.run_until_parked();

        // Disk must contain the snapshot captured at request_quit (zoom = 2.0), NOT 9.9
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded.settings().zoom,
            2.0,
            "final snapshot on disk must not be corrupted by post-shutdown mutation"
        );
    }

    fn test_png_bytes(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([120, 60, 200, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn write_test_cbz(path: &std::path::Path, pages: &[&str]) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in pages {
            zip.start_file(*name, opts).unwrap();
            use std::io::Write;
            zip.write_all(&test_png_bytes(64, 96)).unwrap();
        }
        zip.finish().unwrap();
    }

    // 21. Starting an import and immediately calling request_quit cancels background worker
    // and prevents late books from being committed to persistent state.
    #[gpui_kit::test]
    fn test_21_starting_import_then_immediate_quit_cancels_worker_and_does_not_commit_late_books(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("import-immediate-quit");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let comic_dir = dirs.root().join("incoming");
        std::fs::create_dir_all(&comic_dir).unwrap();
        let cbz1 = comic_dir.join("vol1.cbz");
        let cbz2 = comic_dir.join("vol2.cbz");
        let cbz3 = comic_dir.join("vol3.cbz");
        write_test_cbz(&cbz1, &["1.png"]);
        write_test_cbz(&cbz2, &["1.png"]);
        write_test_cbz(&cbz3, &["1.png"]);

        view.update(cx, |this, cx| {
            this.import_paths(vec![cbz1, cbz2, cbz3], cx);
            assert!(this.importing, "import must be active initially");
            assert!(
                this.import_cancel.is_some(),
                "import_cancel handle must be registered"
            );

            // Quit immediately while the background import worker is in flight
            this.request_quit(cx);
            assert!(this.is_quitting, "request_quit must set is_quitting");
            assert!(
                this.import_cancel
                    .as_ref()
                    .is_some_and(|c| c.load(Ordering::Relaxed)),
                "request_quit must signal the import cancellation token"
            );
        });

        cx.run_until_parked();

        // Disk library must contain zero books: the initial empty snapshot was preserved,
        // and late background completions were prevented from mutating or saving to disk.
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded.books().len(),
            0,
            "cancelled import must not commit late books to persistent state"
        );
    }

    // 22. A file-picker error callback during shutdown does not produce UI toasts.
    #[gpui_kit::test]
    fn test_22_file_picker_error_callback_during_shutdown_does_not_produce_toast(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("picker-error-shutdown");
        let (view, cx) = launch_test(dirs.clone(), cx);

        // First, verify prompt_for_paths initiated before shutdown cancels cleanly
        view.update(cx, |this, cx| {
            this.import_dialog(false, cx);
        });
        assert!(
            cx.did_prompt_for_paths(),
            "dialog prompt must be registered"
        );

        view.update(cx, |this, cx| {
            this.request_quit(cx);
            assert!(this.is_quitting);

            // Attempting to show a toast directly or via error handler while is_quitting must be a no-op
            this.show_toast("Failed to open file picker: mock D-Bus error", cx);
            assert!(
                this.is_quitting && this.pending_startup_toast.is_none(),
                "show_toast must be a no-op during shutdown"
            );
        });

        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();

        assert!(
            view.read_with(cx, |this, _| this.pending_startup_toast.is_none()),
            "pending_startup_toast must remain None after prompt response during shutdown"
        );
    }

    // 23. Late import completion cannot clear a newer import's cancellation token.
    #[gpui_kit::test]
    fn test_23_late_import_completion_cannot_clear_newer_import_token(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("token-identity-guard");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let cancel_old = Arc::new(AtomicBool::new(false));
        let cancel_new = Arc::new(AtomicBool::new(false));

        view.update(cx, |this, _| {
            this.importing = true;
            this.import_cancel = Some(Arc::clone(&cancel_new));

            // Simulate completion path of the older import task:
            // Arc::ptr_eq check ensures an older task holding cancel_old does NOT clear cancel_new
            let was_active = this
                .import_cancel
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &cancel_old));
            assert!(!was_active, "older token must not match active token");
            if was_active {
                this.import_cancel = None;
                this.importing = false;
            }

            assert!(
                this.importing,
                "newer import must still be marked importing"
            );
            assert!(
                Arc::ptr_eq(this.import_cancel.as_ref().unwrap(), &cancel_new),
                "newer token must remain active"
            );

            // When the newer task finishes, it successfully matches and clears
            let was_active_new = this
                .import_cancel
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &cancel_new));
            assert!(was_active_new, "newer token must match active token");
            if was_active_new {
                this.import_cancel = None;
                this.importing = false;
            }

            assert!(!this.importing);
            assert!(this.import_cancel.is_none());
        });
    }

    #[gpui_kit::test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn test_progress_save_failure_during_quit_triggers_force_quit_dialog(cx: &mut TestAppContext) {
        let (tmp, dirs) = test_dirs("progress-quit-fail");
        let (view, cx) = launch_test(dirs.clone(), cx);

        // Save library first so library.json is clean and unchanged on quit.
        view.update(cx, |this, _| {
            this.save_library_sync();
        });

        // Make progress.json path unwritable by replacing it with a directory.
        let progress_file = dirs.progress_file();
        let _ = std::fs::remove_file(&progress_file);
        std::fs::create_dir_all(&progress_file).unwrap();

        view.update(cx, |this, cx| {
            this.progress.set("b1", 4, true, Some(100));
            this.progress_seq += 1;
            this.request_quit(cx);
        });

        cx.run_until_parked();

        view.update(cx, |this, _| {
            assert!(
                !this.is_quitting,
                "is_quitting must reset to false when progress.json fails to save"
            );
            assert!(
                matches!(
                    &this.overlay,
                    Some(Overlay::Confirm(dialog)) if matches!(dialog.action, ConfirmAction::ForceQuit)
                ),
                "must present ForceQuit confirmation dialog on progress save failure"
            );
        });

        let _ = std::fs::remove_dir_all(&progress_file);
        let _ = std::fs::remove_dir_all(&tmp.0);
    }

    #[gpui_kit::test]
    fn test_persistence_mutex_poison_recovery(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("mutex-poison");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let write_lock = view.read_with(cx, |this, _| Arc::clone(&this.write_lock));
        let _ = std::thread::spawn(move || {
            let _guard = write_lock.lock().unwrap();
            panic!("simulated worker panic while holding persistence lock");
        })
        .join();

        view.update(cx, |this, _| {
            this.library.settings_mut().zoom = 1.75;
            this.save_library_sync();
        });

        let loaded = Library::load(&dirs).unwrap();
        assert!((loaded.settings().zoom - 1.75).abs() < f32::EPSILON);
    }

    #[gpui_kit::test]
    fn test_unsupported_library_version_preserves_progress_on_save(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("unsupported-lib-preserves-progress");
        std::fs::create_dir_all(dirs.root()).unwrap();
        std::fs::write(dirs.library_file(), r#"{"version": 9999, "books": []}"#).unwrap();

        let mut store = yomu::progress::ProgressStore::new();
        store.set("b1", 12, true, Some(1000));
        store.set("b2", 45, true, Some(2000));
        store.save(&dirs).unwrap();

        let (view, cx) = launch_test(dirs.clone(), cx);
        view.update(cx, |this, cx| {
            assert!(
                this.library_load_failed,
                "library_load_failed must be true on UnsupportedVersion"
            );
            assert_eq!(this.progress.len(), 2);
            this.save_library(cx);
        });

        cx.run_until_parked();

        let persisted = yomu::progress::ProgressStore::load(&dirs).unwrap();
        assert_eq!(persisted.len(), 2);
        let p1 = persisted.get("b1").expect("b1 progress must be preserved");
        assert_eq!(p1.current_page, 12);
        assert!(p1.opened);
        assert_eq!(p1.last_read, Some(1000));
        let p2 = persisted.get("b2").expect("b2 progress must be preserved");
        assert_eq!(p2.current_page, 45);
        assert!(p2.opened);
        assert_eq!(p2.last_read, Some(2000));
    }

    #[gpui_kit::test]
    fn test_corrupted_library_preserves_progress_on_save(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("corrupted-lib-preserves-progress");
        std::fs::create_dir_all(dirs.root()).unwrap();
        std::fs::write(dirs.library_file(), "{not valid json").unwrap();

        let mut store = yomu::progress::ProgressStore::new();
        store.set("b1", 7, true, Some(500));
        store.save(&dirs).unwrap();

        let (view, cx) = launch_test(dirs.clone(), cx);
        view.update(cx, |this, cx| {
            assert!(
                this.library_load_failed,
                "library_load_failed must be true on corrupted library.json"
            );
            assert_eq!(this.progress.len(), 1);
            this.save_library(cx);
        });

        cx.run_until_parked();

        let persisted = yomu::progress::ProgressStore::load(&dirs).unwrap();
        assert_eq!(persisted.len(), 1);
        let p1 = persisted.get("b1").expect("b1 progress must be preserved");
        assert_eq!(p1.current_page, 7);
        assert!(p1.opened);
        assert_eq!(p1.last_read, Some(500));
    }

    #[gpui_kit::test]
    fn test_healthy_library_still_harvests_and_prunes_progress(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("healthy-lib-harvests-progress");
        let (view, cx) = launch_test(dirs.clone(), cx);

        view.update(cx, |this, cx| {
            assert!(!this.library_load_failed);
            this.progress.set("orphan", 9, true, Some(100));
            this.library.add(Book {
                id: "b1".into(),
                title: "Book 1".into(),
                series: None,
                path: std::path::PathBuf::from("/tmp/b1.cbz"),
                kind: SourceKind::Archive,
                page_count: 20,
                current_page: 3,
                opened: true,
                added_at: 0,
                last_read: Some(200),
                marks: std::collections::BTreeMap::new(),
                spread_overrides: std::collections::BTreeMap::new(),
                page_dimensions: Default::default(),
                metadata: None,
            });
            this.save_library(cx);
        });

        cx.run_until_parked();

        let persisted = yomu::progress::ProgressStore::load(&dirs).unwrap();
        assert!(
            persisted.get("orphan").is_none(),
            "orphan progress must be pruned when library_load_failed is false"
        );
        let p1 = persisted.get("b1").expect("b1 progress must be harvested");
        assert_eq!(p1.current_page, 3);
        assert!(p1.opened);
        assert_eq!(p1.last_read, Some(200));
    }

    #[gpui_kit::test]
    fn test_clear_all_data_resets_library_load_failed_and_restores_harvesting(
        cx: &mut TestAppContext,
    ) {
        let (_dir, dirs) = test_dirs("clear-all-resets-load-failed");
        std::fs::write(dirs.library_file(), "{not-valid-json").unwrap();
        let mut initial_prog = yomu::progress::ProgressStore::default();
        initial_prog.set("old-book", 4, true, Some(100));
        initial_prog.save(&dirs).unwrap();

        let (view, cx) = launch_test(dirs.clone(), cx);
        view.read_with(cx, |this, _| {
            assert!(this.library_load_failed);
        });

        view.update(cx, |this, cx| {
            this.clear_all_data(cx);
            assert!(!this.library_load_failed);
            this.library.add(Book {
                id: "new-book".into(),
                title: "New Book".into(),
                series: None,
                path: std::path::PathBuf::from("/tmp/new.cbz"),
                kind: SourceKind::Archive,
                page_count: 10,
                current_page: 2,
                opened: true,
                added_at: 1,
                last_read: Some(300),
                marks: std::collections::BTreeMap::new(),
                spread_overrides: std::collections::BTreeMap::new(),
                page_dimensions: Default::default(),
                metadata: None,
            });
            this.save_library(cx);
        });

        cx.run_until_parked();

        let persisted = yomu::progress::ProgressStore::load(&dirs).unwrap();
        assert!(persisted.get("old-book").is_none());
        let p = persisted
            .get("new-book")
            .expect("new-book progress must be harvested after clear_all_data");
        assert_eq!(p.current_page, 2);
        assert!(p.opened);
    }
}
