//! Import pipeline, thumbnail cache management, and data reset orchestration.

#![forbid(unsafe_code)]

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use gpui_kit::{Context, PathPromptOptions, Point};
use yomu::library::{self, ThumbnailSize};

use crate::app::state::{ImportEvent, Yomu};
use crate::ui::overlays::{ConfirmAction, ConfirmDialog, Overlay};

impl Yomu {
    pub(crate) fn set_thumbnail_size(&mut self, size: ThumbnailSize, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().thumbnail_size == size {
            return;
        }
        self.library.settings_mut().thumbnail_size = size;
        self.library_pinch_scale = 1.0;
        self.invalidate_cover_cache_size();
        self.save_library(cx);
        cx.notify();

        if let Some(prev) = self.cover_gen_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cover_gen_cancel = Some(Arc::clone(&cancel));

        let jobs: Vec<library::CoverJob> = self
            .library
            .books()
            .iter()
            .map(|b| library::CoverJob {
                id: b.id.clone(),
                path: b.path.clone(),
                kind: b.kind,
            })
            .collect();
        let dirs = (*self.dirs).clone();
        let size_seq = self.cover_coordinator.next_seq();
        let coordinator = Arc::clone(&self.cover_coordinator);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    library::ensure_covers_for_jobs_cancellable_coordinated(
                        &jobs,
                        &dirs,
                        size,
                        Some(&cancel),
                        Some((&coordinator, size_seq)),
                    );
                })
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if matches!(this.overlay, Some(Overlay::Settings)) && !this.is_quitting {
                        this.refresh_cover_cache_size(cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(crate) fn request_clear_thumbnail_cache(&mut self, cx: &mut Context<Self>) {
        let dialog = ConfirmDialog {
            title: "Clear thumbnail cache?".into(),
            message: "Cached cover images will be deleted and regenerated as needed.".into(),
            confirm_label: "Clear Cache",
            action: ConfirmAction::ClearThumbnailCache,
        };
        self.prompt_confirm(dialog, cx);
    }

    pub(crate) fn clear_thumbnail_cache(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if let Some(prev) = self.cover_gen_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cover_gen_cancel = Some(Arc::clone(&cancel));
        let size = self.library.settings().thumbnail_size;
        let jobs: Vec<library::CoverJob> = self
            .library
            .books()
            .iter()
            .map(|b| library::CoverJob {
                id: b.id.clone(),
                path: b.path.clone(),
                kind: b.kind,
            })
            .collect();
        self.details_cover_checked = None;
        self.invalidate_cover_cache_size();
        if let Some(id) = self.selected_book_id.clone() {
            self.check_details_cover(&id, cx);
        }
        let clear_seq = self.cover_coordinator.record_global_clear();
        let coordinator = Arc::clone(&self.cover_coordinator);
        self.spawn_cover_size_task(cx, move |dirs| {
            let _ = coordinator.run_global_clear(|| dirs.clear_covers());
            library::ensure_covers_for_jobs_cancellable_coordinated(
                &jobs,
                dirs,
                size,
                Some(&cancel),
                Some((&coordinator, clear_seq)),
            );
            dirs.try_cache_size_bytes()
        });
        self.show_toast("Thumbnail cache cleared", cx);
        cx.notify();
    }

    pub(crate) fn request_clear_all_data(&mut self, cx: &mut Context<Self>) {
        let dialog = ConfirmDialog {
            title: "Reset all application data?".into(),
            message: "This will permanently remove all books, reading progress, marks, settings, and cached thumbnails.".into(),
            confirm_label: "Reset Everything",
            action: ConfirmAction::ClearAllData,
        };
        self.prompt_confirm(dialog, cx);
    }

    pub(crate) fn clear_all_data(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if let Some(prev) = self.cover_gen_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        if let Some(prev) = self.import_cancel.take() {
            prev.store(true, Ordering::Relaxed);
        }
        self.importing = false;
        self.imported_count = 0;
        self.cleanup_current_reader();
        self.cover_cache.update(cx, |cache, cx| {
            cache.clear_without_window(cx);
        });
        self.selection.clear();
        self.missing_book_ids.clear();
        self.open_group = None;
        self.group_scroll.set_offset(Point::default());
        self.library.clear_all_data();
        self.library_load_failed = false;
        self.progress.clear();
        let defaults = self.library.settings().clone();
        self.view_mode_grid = defaults.view_mode_grid;
        let resolved = crate::ui::theme::resolve_theme_name(
            &defaults.color_scheme,
            defaults.theme_mode,
            self.system_dark,
            &self.custom_themes,
        );
        self.apply_theme(&resolved, cx);
        self.search_query.clear();
        self.search_active = false;
        if let Some(input) = self.search_input.clone() {
            let _ = self.window_handle.update(cx, |_, window, cx| {
                input.update(cx, |state, cx| {
                    state.set_value("", window, cx);
                });
            });
        }
        self.selected_book_id = None;
        self.active_section = crate::ui::sidebar::SidebarSection::AllManga;
        self.active_view = crate::ui::sidebar::MainView::AllManga;
        self.nav_history = vec![crate::app::state::NavDestination::Section(
            crate::ui::sidebar::SidebarSection::AllManga,
        )];
        self.nav_history_idx = 0;
        self.details_cover_checked = None;
        self.details_cover_available = false;
        self.details_cover_seq += 1;
        self.invalidate_cover_cache_size();
        self.cover_size.cached_bytes = None;
        yomu::archive::clear_archive_pool();
        let _clear_seq = self.cover_coordinator.record_global_clear();
        let coordinator = Arc::clone(&self.cover_coordinator);
        self.spawn_cover_size_task(cx, move |dirs| {
            coordinator.run_global_clear(|| dirs.clear_covers())?;
            dirs.try_cache_size_bytes()
        });
        self.save_progress(cx);
        self.save_library(cx);
        self.show_toast("Application data reset to defaults", cx);
        cx.notify();
    }

    pub(crate) fn import_dialog(&mut self, directories: bool, cx: &mut Context<Self>) {
        if self.is_quitting || self.importing || self.overlay.is_some() {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                this.update(cx, |this, cx| {
                    if !this.is_quitting {
                        this.import_paths(paths, cx);
                    }
                })
                .ok();
            }
            Ok(Err(err)) => {
                let message = format!("{err:#}");
                this.update(cx, |this, cx| {
                    if !this.is_quitting {
                        this.show_toast(message, cx);
                    }
                })
                .ok();
            }
            _ => {}
        })
        .detach();
    }

    pub(crate) fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.is_quitting || paths.is_empty() {
            return;
        }
        if self.importing {
            self.show_toast("An import is already in progress", cx);
            return;
        }
        self.importing = true;
        self.imported_count = 0;
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.import_cancel = Some(Arc::clone(&cancel_token));
        cx.notify();

        let dirs = self.dirs.clone();
        let existing = self.library.ids();
        let import_seq = self.cover_coordinator.next_seq();
        let coordinator = Arc::clone(&self.cover_coordinator);
        let (sender, receiver) = mpsc::channel();
        let cancel_worker = Arc::clone(&cancel_token);
        cx.background_executor()
            .spawn(async move {
                let report = library::import_paths_with_progress_cancellable_coordinated(
                    &paths,
                    &dirs,
                    &existing,
                    Some(&cancel_worker),
                    Some((&coordinator, import_seq)),
                    |book| {
                        let _ = sender.send(ImportEvent::Book(book.clone()));
                    },
                );
                let _ = sender.send(ImportEvent::Finished(report));
            })
            .detach();

        let cancel_ui = Arc::clone(&cancel_token);
        cx.spawn(async move |this, cx| {
            let mut empty_wait_ms = 4u64;
            loop {
                let should_stop = this
                    .read_with(cx, |this, _| {
                        this.is_quitting || cancel_ui.load(Ordering::Relaxed)
                    })
                    .unwrap_or(true);
                if should_stop {
                    let _ = this.update(cx, |this, cx| {
                        let was_active = this
                            .import_cancel
                            .as_ref()
                            .is_some_and(|active| Arc::ptr_eq(active, &cancel_ui));
                        if was_active {
                            this.import_cancel = None;
                            this.importing = false;
                            if !cancel_ui.load(Ordering::Relaxed)
                                && this.imported_count > 0
                                && !this.is_quitting
                            {
                                this.save_library(cx);
                            }
                            cx.notify();
                        }
                    });
                    break;
                }

                // Drain up to 32 queued import events per UI update without any artificial
                // per-book sleeps, yielding via a brief timer only when the channel is empty.
                let mut batch = Vec::new();
                let mut disconnected = false;
                while batch.len() < 32 {
                    match receiver.try_recv() {
                        Ok(ev) => {
                            let is_done = matches!(ev, ImportEvent::Finished(_));
                            batch.push(ev);
                            if is_done {
                                break;
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }

                let mut finished = false;
                if !batch.is_empty() {
                    empty_wait_ms = 4;
                    let _ = this
                        .update(cx, |this, cx| {
                            let is_active = this
                                .import_cancel
                                .as_ref()
                                .is_some_and(|active| Arc::ptr_eq(active, &cancel_ui));
                            let cancelled = cancel_ui.load(Ordering::Relaxed);
                            let mut added_any = false;
                            for event in batch {
                                match event {
                                    ImportEvent::Book(book) => {
                                        if this.is_quitting || cancelled || !is_active {
                                            continue;
                                        }
                                        this.missing_book_ids.remove(&book.id);
                                        if this.library.add(book) {
                                            this.imported_count += 1;
                                            added_any = true;
                                        }
                                    }
                                    ImportEvent::Finished(report) => {
                                        finished = true;
                                        let was_active = this
                                            .import_cancel
                                            .as_ref()
                                            .is_some_and(|active| Arc::ptr_eq(active, &cancel_ui));
                                        let cancelled = cancel_ui.load(Ordering::Relaxed);
                                        if was_active {
                                            this.import_cancel = None;
                                            this.importing = false;
                                            if !cancelled
                                                && this.imported_count > 0
                                                && !this.is_quitting
                                            {
                                                if report.added.iter().any(|b| b.series.is_some()) {
                                                    this.library.settings_mut().group_series = true;
                                                }
                                                this.invalidate_cover_cache_size();
                                                if matches!(this.overlay, Some(Overlay::Settings)) {
                                                    this.refresh_cover_cache_size(cx);
                                                }
                                                this.save_library(cx);
                                            }
                                        }
                                        if was_active && !this.is_quitting && !cancelled {
                                            this.show_toast(report.summary(), cx);
                                        } else if was_active {
                                            cx.notify();
                                        }
                                    }
                                }
                            }
                            if added_any && !finished {
                                this.save_library_debounced(cx);
                                cx.notify();
                            } else if !finished && is_active {
                                cx.notify();
                            }
                        })
                        .ok();
                }

                if finished {
                    break;
                }
                if disconnected {
                    let _ = this
                        .update(cx, |this, cx| {
                            let was_active = this
                                .import_cancel
                                .as_ref()
                                .is_some_and(|active| Arc::ptr_eq(active, &cancel_ui));
                            if was_active {
                                this.import_cancel = None;
                                this.importing = false;
                                if !cancel_ui.load(Ordering::Relaxed)
                                    && this.imported_count > 0
                                    && !this.is_quitting
                                {
                                    this.save_library(cx);
                                }
                                cx.notify();
                            }
                        })
                        .ok();
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(empty_wait_ms))
                    .await;
                empty_wait_ms = (empty_wait_ms * 2).min(50);
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Write;
    use std::rc::Rc;

    use gpui_kit::{AppContext, Entity, KeyBinding, TestAppContext, VisualTestContext};
    use yomu::library::{DataDirs, Library};

    use crate::Quit;
    use crate::app::state::Yomu;
    use crate::app::test_support::test_dirs;

    fn launch_test(
        dirs: DataDirs,
        cx: &mut TestAppContext,
    ) -> (Entity<Yomu>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
        });
        let host = Rc::new(RefCell::new(None));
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
            zip.write_all(&test_png_bytes(64, 96)).unwrap();
        }
        zip.finish().unwrap();
    }

    #[gpui_kit::test]
    fn test_clear_all_data_cancels_active_import_and_keeps_library_empty(cx: &mut TestAppContext) {
        let (_tmp, dirs) = test_dirs("clear-all-data-cancels-import");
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

            this.clear_all_data(cx);
            assert!(
                !this.importing,
                "clear_all_data must reset importing flag immediately"
            );
            assert_eq!(
                this.imported_count, 0,
                "clear_all_data must reset imported_count"
            );
            assert!(
                this.import_cancel.is_none(),
                "clear_all_data must clear import_cancel"
            );
            assert!(
                this.library.books().is_empty(),
                "clear_all_data must clear library books"
            );
        });

        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            assert!(
                this.library.books().is_empty(),
                "cancelled import must not add books back into library"
            );
            assert!(!this.importing, "importing must remain false after reset");
            assert_eq!(this.imported_count, 0);
            assert!(
                this.import_cancel.is_none(),
                "import_cancel must remain None after reset"
            );
        });

        let loaded = Library::load(&dirs).unwrap();
        assert!(
            loaded.books().is_empty(),
            "library.json must remain empty after cancelled import"
        );
    }

    #[gpui_kit::test]
    fn test_clear_all_data_allows_immediate_reimport_without_stale_cancellation(
        cx: &mut TestAppContext,
    ) {
        let (_tmp, dirs) = test_dirs("clear-all-data-reimport");
        let (view, cx) = launch_test(dirs.clone(), cx);

        let comic_dir = dirs.root().join("incoming");
        std::fs::create_dir_all(&comic_dir).unwrap();
        let cbz1 = comic_dir.join("old1.cbz");
        let cbz2 = comic_dir.join("old2.cbz");
        let cbz3 = comic_dir.join("new1.cbz");
        write_test_cbz(&cbz1, &["1.png"]);
        write_test_cbz(&cbz2, &["1.png"]);
        write_test_cbz(&cbz3, &["1.png"]);

        view.update(cx, |this, cx| {
            this.import_paths(vec![cbz1, cbz2], cx);
            this.clear_all_data(cx);
            assert!(!this.importing);
            assert!(this.import_cancel.is_none());

            this.import_paths(vec![cbz3], cx);
            assert!(this.importing, "new import after reset must start cleanly");
            assert!(this.import_cancel.is_some());
        });

        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            assert!(!this.importing);
            assert!(this.import_cancel.is_none());
            assert_eq!(
                this.library.books().len(),
                1,
                "only the post-reset import book should be present"
            );
            assert_eq!(this.library.books()[0].title, "new1");
        });

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.books().len(), 1);
        assert_eq!(loaded.books()[0].title, "new1");
    }
}
