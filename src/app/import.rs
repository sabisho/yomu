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
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    library::ensure_covers_for_jobs_cancellable(&jobs, &dirs, size, Some(&cancel));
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
        let dirs = Arc::clone(&self.dirs);
        self.details_cover_checked = None;
        self.invalidate_cover_cache_size();
        self.cover_size.scanning = true;
        let seq = self.cover_size.seq;
        if let Some(id) = self.selected_book_id.clone() {
            self.check_details_cover(&id, cx);
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _ = dirs.clear_covers();
                    library::ensure_covers_for_jobs_cancellable(&jobs, &dirs, size, Some(&cancel));
                    dirs.try_cache_size_bytes()
                })
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.cover_size.seq == seq && !this.is_quitting {
                        this.cover_size.scanning = false;
                        match result {
                            Ok(bytes) => {
                                this.cover_size.cached_bytes = Some(bytes);
                                this.cover_size.error = false;
                            }
                            Err(err) => {
                                eprintln!("yomu: failed to calculate cover cache size: {err:#}");
                                this.cover_size.cached_bytes = None;
                                this.cover_size.error = true;
                            }
                        }
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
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
        self.cleanup_current_reader();
        self.cover_cache.update(cx, |cache, cx| {
            cache.clear_without_window(cx);
        });
        self.selection.clear();
        self.open_group = None;
        self.group_scroll.set_offset(Point::default());
        self.library.clear_all_data();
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
        self.cover_size.scanning = true;
        self.cover_size.cached_bytes = None;
        let seq = self.cover_size.seq;
        let dirs = Arc::clone(&self.dirs);
        yomu::archive::clear_archive_pool();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    dirs.clear_covers()?;
                    dirs.try_cache_size_bytes()
                })
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.cover_size.seq == seq && !this.is_quitting {
                        this.cover_size.scanning = false;
                        match result {
                            Ok(bytes) => {
                                this.cover_size.cached_bytes = Some(bytes);
                                this.cover_size.error = false;
                            }
                            Err(err) => {
                                eprintln!("yomu: failed to clear cover cache: {err:#}");
                                this.cover_size.cached_bytes = None;
                                this.cover_size.error = true;
                            }
                        }
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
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
        self.importing_title = None;
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.import_cancel = Some(Arc::clone(&cancel_token));
        cx.notify();

        let dirs = self.dirs.clone();
        let existing = self.library.ids();
        let (sender, receiver) = mpsc::channel();
        let cancel_worker = Arc::clone(&cancel_token);
        cx.background_executor()
            .spawn(async move {
                let report = library::import_paths_with_progress_cancellable(
                    &paths,
                    &dirs,
                    &existing,
                    Some(&cancel_worker),
                    |book| {
                        let _ = sender.send(ImportEvent::Book(book.clone()));
                    },
                );
                let _ = sender.send(ImportEvent::Finished(report));
            })
            .detach();

        let cancel_ui = Arc::clone(&cancel_token);
        cx.spawn(async move |this, cx| {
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
                            this.importing_title = None;
                            if this.imported_count > 0 && !this.is_quitting {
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
                    let _ = this
                        .update(cx, |this, cx| {
                            let mut added_any = false;
                            for event in batch {
                                match event {
                                    ImportEvent::Book(book) => {
                                        if this.is_quitting || cancel_ui.load(Ordering::Relaxed) {
                                            continue;
                                        }
                                        let title = book.title.clone();
                                        if this.library.add(book) {
                                            this.imported_count += 1;
                                            added_any = true;
                                        }
                                        this.importing_title = Some(title);
                                    }
                                    ImportEvent::Finished(report) => {
                                        finished = true;
                                        let was_active = this
                                            .import_cancel
                                            .as_ref()
                                            .is_some_and(|active| Arc::ptr_eq(active, &cancel_ui));
                                        if was_active {
                                            this.import_cancel = None;
                                            this.importing = false;
                                            this.importing_title = None;
                                            if this.imported_count > 0 && !this.is_quitting {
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
                                        if !this.is_quitting && !cancel_ui.load(Ordering::Relaxed) {
                                            this.show_toast(report.summary(), cx);
                                        } else {
                                            cx.notify();
                                        }
                                    }
                                }
                            }
                            if added_any && !finished {
                                this.save_library_debounced(cx);
                                cx.notify();
                            } else if !finished {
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
                                this.importing_title = None;
                                if this.imported_count > 0 && !this.is_quitting {
                                    this.save_library(cx);
                                }
                                cx.notify();
                            }
                        })
                        .ok();
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
            }
        })
        .detach();
    }
}
