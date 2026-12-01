//! yomu: a minimal, GPU-accelerated, Wayland-native manga reader.

#![forbid(unsafe_code)]

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[global_allocator]
static GLOBAL_ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::component::Theme as KitTheme;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, ExternalPaths, KeyBinding, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Point, ScrollDelta,
    ScrollEvent, SharedString, TitlebarOptions, TouchPhase, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, actions, application, div, point, prelude::*,
    px, size,
};
#[cfg(test)]
use gpui_kit::{Pixels, RenderImage};
#[cfg(test)]
use yomu::layout;
use yomu::{
    layout::{Arrive, FitMode, PageLayout, ReadingDirection},
    library::{self, ThumbnailSize},
    motion,
};

pub use yomu::util::now_secs;

actions!(
    yomu,
    [
        ToggleFullscreen,
        ToggleSidebar,
        ImportFiles,
        ImportFolder,
        OpenSettings,
        Quit
    ]
);

mod app;
mod ui;

pub use app::{
    DRAG_THRESHOLD, EDGE_EPS, HUD_SECS, ImportEvent, LINE_STEP, NavDestination, ReaderScrollHandle,
    Side, WHEEL_LINE, Yomu,
};

#[cfg(test)]
use ui::library_view::directory_groups;
use ui::overlays::Overlay;
use ui::reader::{Reader, WheelParams, viewport_of};

pub(crate) struct SettingsModal {
    yomu: Entity<Yomu>,
}

impl SettingsModal {
    pub(crate) fn new(yomu: Entity<Yomu>, cx: &mut Context<Self>) -> Self {
        cx.observe(&yomu, |_, _, cx| cx.notify()).detach();
        Self { yomu }
    }
}

impl Render for SettingsModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let yomu_scroll = self.yomu.clone();
        let yomu_down = self.yomu.clone();
        let modal_h = px(518.).min((window.viewport_size().height - px(50.)).max(px(278.)));
        div()
            .id("settings-modal-root")
            .w_full()
            .h(modal_h)
            .overflow_hidden()
            .on_scroll(move |event: &ScrollEvent, _, cx| {
                yomu_scroll.update(cx, |this, cx| {
                    this.handle_ui_scroll(event, false, cx);
                });
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                yomu_down.update(cx, |this, _| {
                    this.library_scroll_controller.cancel_inertia();
                });
            })
            .child(
                self.yomu
                    .update(cx, |this, cx| this.render_settings_content(window, cx)),
            )
    }
}

impl Yomu {
    pub(crate) fn toggle_vim_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.library.settings_mut().vim_mode = enabled;
        self.save_library(cx);
        cx.notify();
    }

    pub fn toggle_group_series(&mut self, group: bool, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.library.settings_mut().group_series = group;
        if !group {
            self.open_group = None;
            self.group_scroll.set_offset(Point::default());
        }
        self.save_library(cx);
        cx.notify();
    }

    /// Seconds since the previous animated frame, with display VSync low-pass filtering.
    ///
    /// On the very first animated frame after idle (`last_frame == None`), returns
    /// `motion::DEFAULT_FRAME_DT` without seeding `dt_smoothed` so input-to-render latency
    /// does not bias the VSync filter.
    fn frame_delta(&mut self, now: Instant) -> f32 {
        #[cfg(test)]
        {
            if let Some(dt) = self.frame_dt {
                return dt;
            }
        }
        let Some(previous) = self.last_frame else {
            return motion::DEFAULT_FRAME_DT;
        };
        let raw_dt = now.duration_since(previous).as_secs_f32();
        if !raw_dt.is_finite() || raw_dt <= 0.0 {
            return 0.0;
        }
        // Resume from sleep or a long stall: reset the VSync filter and cap the step.
        if raw_dt > 0.25 {
            self.dt_smoothed = None;
            return motion::MAX_FRAME_SECS;
        }

        // Display VSync frame-delta filter:
        // Wayland compositor frame callbacks fluctuate by ±1-3ms due to process scheduling latency,
        // even when scanout is locked to the physical display's fixed hardware refresh cycle.
        // Feeding raw jittery CPU timestamps into inertial momentum causes visible micro-jitter.
        // When consecutive frames arrive within normal scheduling variance (0.6x to 1.6x of the
        // running frame interval), apply a low-pass filter to absorb timer noise.
        // True frame drops (>1.6x) or rate changes immediately update the interval without lag.
        let dt = match self.dt_smoothed {
            Some(smoothed) if raw_dt >= smoothed * 0.6 && raw_dt <= smoothed * 1.6 => {
                let filtered = smoothed * 0.8 + raw_dt * 0.2;
                self.dt_smoothed = Some(filtered);
                filtered
            }
            _ => {
                self.dt_smoothed = Some(raw_dt);
                raw_dt
            }
        };

        motion::clamp_frame_dt(dt)
    }

    /// Schedule a single coalesced stillness-timeout check for Linux/Windows trackpad inertia
    /// so we never spin `request_animation_frame()` while fingers are resting on the touchpad.
    pub(crate) fn schedule_stillness_check(
        &mut self,
        is_collections: bool,
        cx: &mut Context<Self>,
    ) {
        if ui::scroll::PlatformScrollController::has_native_momentum() {
            return;
        }
        let seq = if is_collections {
            self.collections_stillness_seq = self.collections_stillness_seq.wrapping_add(1);
            self.collections_stillness_seq
        } else {
            self.library_stillness_seq = self.library_stillness_seq.wrapping_add(1);
            self.library_stillness_seq
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(yomu::motion::INERTIA_STILLNESS_THRESHOLD)
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.is_quitting {
                        return;
                    }
                    let (current_seq, controller) = if is_collections {
                        (
                            this.collections_stillness_seq,
                            &mut this.collections_scroll_controller,
                        )
                    } else {
                        (
                            this.library_stillness_seq,
                            &mut this.library_scroll_controller,
                        )
                    };
                    if current_seq != seq {
                        return;
                    }
                    if controller.check_stillness_timeout(Instant::now()) {
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(crate) fn handle_ui_scroll(
        &mut self,
        event: &ScrollEvent,
        is_collections: bool,
        cx: &mut Context<Self>,
    ) {
        let scroll_handle = if is_collections {
            self.collections_scroll.base_handle().clone()
        } else {
            self.current_scroll_handle()
        };
        let (animating, awaiting) = {
            let controller = if is_collections {
                &mut self.collections_scroll_controller
            } else {
                &mut self.library_scroll_controller
            };
            (
                controller.handle_wheel(event, &scroll_handle),
                controller.is_awaiting_release(),
            )
        };
        if animating {
            cx.notify();
        } else if awaiting {
            self.schedule_stillness_check(is_collections, cx);
        }
    }

    // ------------------------------------------------------------------------------------
    // Housekeeping
    // ------------------------------------------------------------------------------------

    pub(crate) fn show_toast(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let msg: SharedString = message.into();
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toast = Some(msg.clone());
        let _ = self.window_handle.update(cx, |_, window, cx| {
            if let Some(Some(_)) = window.root::<gpui_kit::component::Root>() {
                window.push_notification(Notification::info(msg), cx);
            }
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.toast_seq == seq {
                        this.toast = None;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// A short message at the top of the reader (zoom level, fit mode, errors).
    pub(crate) fn show_hud(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if self.reader.is_none() {
            self.show_toast(message, cx);
            return;
        }
        self.hud_seq += 1;
        let seq = self.hud_seq;
        self.hud = Some(message.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(HUD_SECS))
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if !this.is_quitting && this.hud_seq == seq {
                        this.hud = None;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------
    // Menus and dialogs
    // ------------------------------------------------------------------------------------

    /// Close the current overlay without touching anything else.
    pub(crate) fn dismiss(&mut self) {
        if self.overlay.take().is_some() {
            self.overlay_closed_at = Some(Instant::now());
        }
    }

    /// Escape / click outside. Cancelling the "reset settings?" question goes back to Settings.
    pub(crate) fn close_overlay_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let back_to_settings = self.confirm_return_to_settings
            && matches!(
                &self.overlay,
                Some(Overlay::Confirm(dialog)) if dialog.action.returns_to_settings()
            );
        self.confirm_return_to_settings = false;
        self.dismiss();
        self.library_scroll_controller.reset();
        window.close_dialog(cx);
        if back_to_settings {
            self.overlay = Some(Overlay::Settings);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Escape / click outside (without a Window reference, used by tests).
    #[cfg(test)]
    pub(crate) fn close_overlay(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let back_to_settings = self.confirm_return_to_settings
            && matches!(
                &self.overlay,
                Some(Overlay::Confirm(dialog)) if dialog.action.returns_to_settings()
            );
        self.confirm_return_to_settings = false;
        self.dismiss();
        if back_to_settings {
            self.overlay = Some(Overlay::Settings);
        }
        let _ = self.window_handle.update(cx, move |_, window, cx| {
            window.close_dialog(cx);
        });
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Settings
    // ------------------------------------------------------------------------------------

    pub(crate) fn show_settings_dialog_on_window(
        window: &mut Window,
        cx: &mut App,
        yomu: Entity<Self>,
    ) {
        let yomu_for_focus = yomu.clone();
        let modal = cx.new(|cx| SettingsModal::new(yomu.clone(), cx));
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                let focus = yomu_for_focus.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
            }
            let yomu_close = yomu.clone();
            let viewport = window.viewport_size();
            let dialog_h = px(520.).min((viewport.height - px(48.)).max(px(280.)));
            dialog
                .p_0()
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .close_button(true)
                .centered()
                .w(px(840.))
                .h(dialog_h)
                .max_w(px(960.))
                .on_close(move |_, window, cx| {
                    yomu_close.update(cx, |this, cx| {
                        if matches!(this.overlay, Some(Overlay::Settings)) {
                            this.dismiss();
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    });
                })
                .child(modal.clone())
        });
    }

    pub(crate) fn open_settings_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if matches!(self.overlay, Some(Overlay::Settings)) {
            window.close_dialog(cx);
            self.dismiss();
            self.library_scroll_controller.reset();
            cx.notify();
            return;
        }
        if self.overlay.is_some() {
            return;
        }
        self.library_scroll_controller.reset();
        self.overlay = Some(Overlay::Settings);
        self.refresh_cover_cache_size(cx);
        cx.notify();
        let entity = cx.entity().clone();
        Self::show_settings_dialog_on_window(window, cx, entity);
    }

    #[cfg(test)]
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if matches!(self.overlay, Some(Overlay::Settings)) {
            self.close_overlay(cx);
            return;
        }
        if self.overlay.is_some() {
            return;
        }
        self.overlay = Some(Overlay::Settings);
        self.refresh_cover_cache_size(cx);
        cx.notify();
        let entity = cx.entity().clone();
        let _ = self.window_handle.update(cx, move |_, window, cx| {
            Self::show_settings_dialog_on_window(window, cx, entity);
        });
    }

    // ------------------------------------------------------------------------------------
    // Selection and bulk removal
    // ------------------------------------------------------------------------------------

    /// Book ids in the currently viewed scope (the open group, or the full library, filtered by active search query).
    #[cfg(test)]
    pub(crate) fn current_view_order(&self) -> Vec<String> {
        self.current_view_order_shared().to_vec()
    }

    pub(crate) fn filtered_books_in_current_view(
        &self,
        query: &str,
    ) -> (Vec<&yomu::library::Book>, usize) {
        let sorted = self.get_sorted_books();
        let pq = yomu::search::PreparedQuery::new(query);
        let mut group_count = sorted.len();

        let books = if let Some(open_key) = self.open_group.as_deref() {
            let group_exists = sorted
                .iter()
                .any(|book| ui::library_view::book_belongs_to_group(book, open_key));
            if group_exists {
                group_count = 0;
                let mut group_books = Vec::new();
                for book in sorted {
                    if ui::library_view::book_belongs_to_group(book, open_key) {
                        group_count += 1;
                        if pq.matches(&book.title, &book.path, book.series.as_deref()) {
                            group_books.push(book);
                        }
                    }
                }
                group_books
            } else {
                group_count = 0;
                sorted
                    .into_iter()
                    .filter(|book| pq.matches(&book.title, &book.path, book.series.as_deref()))
                    .collect()
            }
        } else {
            sorted
                .into_iter()
                .filter(|book| pq.matches(&book.title, &book.path, book.series.as_deref()))
                .collect()
        };

        (books, group_count)
    }

    pub(crate) fn current_view_order_shared(&self) -> Rc<[String]> {
        let mutation_seq = self.library.mutation_seq();
        let books_len = self.library.books().len();
        let query = self.search_query.trim();
        let sort_by = self.library.settings().sort_by;
        let sort_direction = self.library.settings().sort_direction;
        let group_series = self.library.settings().group_series;
        let open_group = self.open_group.as_deref();
        let effective_progress_seq = if matches!(
            sort_by,
            yomu::library::SortBy::LastRead | yomu::library::SortBy::Progress
        ) {
            self.progress_seq
        } else {
            0
        };

        let mut cache = self.current_view_order_cache.borrow_mut();
        if let Some(cached) = cache.as_ref()
            && cached.mutation_seq == mutation_seq
            && cached.progress_seq == effective_progress_seq
            && cached.books_len == books_len
            && cached.search_query == query
            && cached.sort_by == sort_by
            && cached.sort_direction == sort_direction
            && cached.group_series == group_series
            && cached.open_group.as_deref() == open_group
        {
            return Rc::clone(&cached.ids);
        }

        let (books, group_count) = self.filtered_books_in_current_view(query);
        let ids: Rc<[String]> = books
            .into_iter()
            .map(|book| book.id.clone())
            .collect::<Vec<_>>()
            .into();
        *cache = Some(app::state::CurrentViewOrderCache {
            mutation_seq,
            progress_seq: effective_progress_seq,
            books_len,
            search_query: query.to_string(),
            sort_by,
            sort_direction,
            group_series,
            open_group: open_group.map(str::to_owned),
            ids: Rc::clone(&ids),
            group_count,
        });
        ids
    }

    pub(crate) fn current_view_group_count(&self) -> usize {
        let _ = self.current_view_order_shared();
        self.current_view_order_cache
            .borrow()
            .as_ref()
            .map_or(0, |cache| cache.group_count)
    }

    pub(crate) fn continue_reading_count(&self) -> usize {
        let mutation_seq = self.library.mutation_seq();
        let progress_seq = self.progress_seq;
        let books_len = self.library.books().len();
        let mut cache = self.continue_reading_count_cache.borrow_mut();
        if let Some(cached) = *cache
            && cached.mutation_seq == mutation_seq
            && cached.progress_seq == progress_seq
            && cached.books_len == books_len
        {
            return cached.count;
        }

        let count = self
            .library
            .books()
            .iter()
            .filter(|book| book.has_progress())
            .count();
        *cache = Some(app::state::ContinueReadingCountCache {
            mutation_seq,
            progress_seq,
            books_len,
            count,
        });
        count
    }

    pub(crate) fn prune_open_group(&mut self) {
        if self.open_group.is_some() {
            let still_exists = self.open_group.as_deref().is_some_and(|open_key| {
                self.library
                    .books()
                    .iter()
                    .any(|b| ui::library_view::book_belongs_to_group(b, open_key))
            });
            if !still_exists {
                self.open_group = None;
                self.group_scroll.set_offset(Point::default());
            }
        }
    }

    pub(crate) fn selected_ids(&self) -> Vec<String> {
        let order = self.current_view_order_shared();
        self.selection.in_order(&order)
    }

    pub(crate) fn prune_selection(&mut self) {
        let existing = self.library.ids();
        self.selection.retain_existing(&existing);
    }

    /// A click on a book card with the given modifiers. Returns `false` if it is a plain click
    /// that should open the book instead.
    pub(crate) fn select_click(
        &mut self,
        id: &str,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !ctrl && !shift && self.selection.is_empty() {
            return false;
        }
        let order = self.current_view_order_shared();
        let handled = self.selection.click(&order, id, ctrl, shift);
        if handled {
            cx.notify();
        }
        handled
    }

    pub(crate) fn toggle_group_selection(&mut self, member_ids: &[String], cx: &mut Context<Self>) {
        let state = ui::library_view::compute_group_selection_state(
            member_ids.iter().map(String::as_str),
            &self.selection,
        );
        match state {
            ui::library_view::GroupSelectionState::FullySelected => {
                self.selection.deselect_many(member_ids);
            }
            ui::library_view::GroupSelectionState::PartiallySelected
            | ui::library_view::GroupSelectionState::Unselected => {
                self.selection.select_many(member_ids);
            }
        }
        cx.notify();
    }

    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        let order = self.current_view_order_shared();
        self.selection.select_all(&order);
        cx.notify();
    }

    pub(crate) fn unselect_all(&mut self, cx: &mut Context<Self>) {
        self.selection.clear();
        cx.notify();
    }

    pub(crate) fn enter_group(&mut self, key: String, cx: &mut Context<Self>) {
        let name = key.rsplit(['/', '\\']).next().unwrap_or(&key).to_string();
        self.enter_group_named(key, name, cx);
    }

    pub(crate) fn enter_group_named(&mut self, key: String, name: String, cx: &mut Context<Self>) {
        self.group_scroll.set_offset(Point::default());
        self.navigate_to_dest(NavDestination::Group { key, name }, cx);
    }

    pub(crate) fn exit_group(&mut self, cx: &mut Context<Self>) {
        self.group_scroll.set_offset(Point::default());
        if matches!(
            self.nav_history.get(self.nav_history_idx),
            Some(NavDestination::Group { .. })
        ) {
            self.navigate_back(cx);
        } else {
            self.open_group = None;
            self.navigate_to_dest(NavDestination::Section(self.active_section), cx);
        }
    }

    pub(crate) fn on_library_pinch(
        &mut self,
        delta: f32,
        phase: TouchPhase,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        if phase == TouchPhase::Started || phase == TouchPhase::Cancelled {
            return;
        }
        if phase == TouchPhase::Ended {
            let current = self.library.settings().thumbnail_size;
            let effective_w = current.card_width() * self.library_pinch_scale;
            let new_size = if effective_w < 200.0 {
                ThumbnailSize::Small
            } else if effective_w < 245.0 {
                ThumbnailSize::Medium
            } else {
                ThumbnailSize::Large
            };
            if new_size != current {
                let preserved_scale = (effective_w / new_size.card_width()).clamp(0.65, 1.65);
                self.set_thumbnail_size(new_size, cx);
                self.library_pinch_scale = preserved_scale;
                cx.notify();
            }
            return;
        }
        if delta.abs() > 1e-5 {
            let factor = (1.0 + delta).clamp(0.5, 2.0);
            self.library_pinch_scale = (self.library_pinch_scale * factor).clamp(0.65, 1.65);
            cx.notify();
        }
    }

    // ------------------------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------------------------

    fn render_reader(&self, reader: &Reader, cx: &mut Context<Self>) -> AnyElement {
        let vp = reader.viewport;

        let reader_scroll_handle = if reader.continuous {
            let doc_height = reader.continuous_total_height(&vp);
            if doc_height > vp.height {
                let max_offset = (doc_height - vp.height).max(0.0);
                Some(ReaderScrollHandle {
                    bounds: Bounds {
                        origin: point(px(0.), px(0.)),
                        size: size(px(vp.width), px(vp.height)),
                    },
                    offset_y: reader.off.1,
                    content_height: doc_height,
                    sync: self.reader_scroll_sync.clone(),
                    max_offset,
                })
            } else {
                None
            }
        } else {
            None
        };

        let yomu = cx.entity();
        let props = ui::reader::ReaderProps {
            reader,
            colors: self.colors,
            radius: px(self.radius_px()),
            book_title: reader.book_title.clone(),
            hud: self.hud.clone(),
            scroll_handle: reader_scroll_handle.as_ref(),
            header_menu_open: self.reader_header_menu_mask != 0,
            vim_mode: self.is_vim_enabled(),
        };

        let yomu_back = yomu.clone();
        let on_back = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            yomu_back.update(cx, |this, cx| this.close_book(window, cx));
        };

        let yomu_fit = yomu.clone();
        let on_set_fit = move |mode: FitMode, _: &mut Window, cx: &mut App| {
            yomu_fit.update(cx, |this, cx| this.set_fit(mode, cx));
        };

        let yomu_layout = yomu.clone();
        let on_set_layout = move |layout: PageLayout, _: &mut Window, cx: &mut App| {
            yomu_layout.update(cx, |this, cx| this.set_page_layout(layout, cx));
        };

        let yomu_direction = yomu.clone();
        let on_set_direction = move |dir: ReadingDirection, _: &mut Window, cx: &mut App| {
            yomu_direction.update(cx, |this, cx| this.set_reading_direction(dir, cx));
        };

        let yomu_cover = yomu.clone();
        let on_toggle_cover = move |cover: bool, _: &mut Window, cx: &mut App| {
            yomu_cover.update(cx, |this, cx| this.set_first_page_is_cover(cover, cx));
        };

        let yomu_override = yomu.clone();
        let on_set_spread_override = move |override_mode: yomu::library::PageSpreadOverride,
                                           _: &mut Window,
                                           cx: &mut App| {
            yomu_override.update(cx, |this, cx| {
                this.set_page_spread_override(override_mode, cx)
            });
        };

        let yomu_prev = yomu.clone();
        let on_turn_prev = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            yomu_prev.update(cx, |this, cx| {
                this.turn_by(false, 1, Arrive::Start, cx);
            });
        };

        let yomu_next = yomu.clone();
        let on_turn_next = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            yomu_next.update(cx, |this, cx| {
                this.turn_by(true, 1, Arrive::Start, cx);
            });
        };

        let yomu_menu = yomu.clone();
        let on_menu_open_change = move |bit: u8, open: bool, _: &mut Window, cx: &mut App| {
            yomu_menu.update(cx, |this, cx| {
                let bit_mask = 1u8 << bit;
                let prev = this.reader_header_menu_mask;
                if open {
                    this.reader_header_menu_mask |= bit_mask;
                } else {
                    this.reader_header_menu_mask &= !bit_mask;
                }
                if this.reader_header_menu_mask != prev {
                    cx.notify();
                }
            });
        };

        let yomu_down = yomu.clone();
        let on_mouse_down = move |event: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            yomu_down.update(cx, |this, _| {
                this.drag_start((f32::from(event.position.x), f32::from(event.position.y)));
            });
        };

        let yomu_move = yomu.clone();
        let on_mouse_move = move |event: &MouseMoveEvent, window: &mut Window, cx: &mut App| {
            let at = (f32::from(event.position.x), f32::from(event.position.y));
            let pressed = event.pressed_button == Some(MouseButton::Left);
            let vp = viewport_of(window);
            yomu_move.update(cx, |this, cx| {
                this.cursor_pos = Some(at);
                this.drag_move(at, pressed, vp, cx);
            });
        };

        let yomu_up = yomu.clone();
        let on_mouse_up = move |event: &MouseUpEvent, window: &mut Window, cx: &mut App| {
            let x = f32::from(event.position.x);
            let vp = viewport_of(window);
            yomu_up.update(cx, |this, cx| {
                this.drag_end(x, vp, cx);
            });
        };

        let yomu_wheel = yomu.clone();
        let on_scroll = move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
            let delta = event.delta.pixel_delta(px(WHEEL_LINE));
            let discrete = matches!(event.delta, ScrollDelta::Lines(_));
            let control = event.modifiers.control || event.modifiers.platform;
            let params = WheelParams::new(
                (f32::from(delta.x), f32::from(delta.y)),
                control,
                (f32::from(event.position.x), f32::from(event.position.y)),
                discrete,
                event.touch_phase,
                viewport_of(window),
            );
            yomu_wheel.update(cx, |this, cx| {
                this.on_wheel(params, cx);
            });
        };

        let yomu_pinch = yomu;
        let on_pinch = move |event: &PinchEvent, window: &mut Window, cx: &mut App| {
            let at = (f32::from(event.position.x), f32::from(event.position.y));
            let delta = event.delta;
            let phase = event.phase;
            let vp = viewport_of(window);
            yomu_pinch.update(cx, |this, cx| {
                this.on_pinch(at, delta, phase, vp, cx);
            });
        };

        ui::reader::render_reader(
            props,
            on_back,
            on_set_fit,
            on_set_layout,
            on_set_direction,
            on_toggle_cover,
            on_set_spread_override,
            on_turn_prev,
            on_turn_next,
            on_menu_open_change,
            on_mouse_down,
            on_mouse_move,
            on_mouse_up,
            on_scroll,
            on_pinch,
        )
    }
}

impl Render for Yomu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(msg) = self.pending_startup_toast.take()
            && matches!(window.root::<gpui_kit::component::Root>(), Some(Some(_)))
        {
            window.push_notification(Notification::info(msg), cx);
        }
        if let Some(target_y) = self.reader_scroll_sync.take()
            && let Some(reader) = self.reader.as_mut()
        {
            reader.scroll_target.1 = target_y;
            reader.off.1 = target_y;
        }

        if !self.garbage.is_empty() {
            for image in self.garbage.drain(..) {
                let _ = window.drop_image(image);
            }
        }
        // Animations are driven by the time between frames, never by a frame count, and only
        // ask for another frame while something is actually moving.
        let now = Instant::now();
        let dt = self.frame_delta(now);
        let reader_animating = self.sync_reader(window, cx, dt);
        let (scroll_animating, collections_animating, view_swipe_animating) =
            if self.reader.is_none() {
                let scroll_handle = self.current_scroll_handle();
                if self.library_scroll_controller.is_awaiting_release() {
                    self.library_scroll_controller.check_stillness_timeout(now);
                }
                let s = self.library_scroll_controller.step(dt, &scroll_handle);
                let collections_handle = self.collections_scroll.base_handle().clone();
                if self.collections_scroll_controller.is_awaiting_release() {
                    self.collections_scroll_controller
                        .check_stillness_timeout(now);
                }
                let c = self
                    .collections_scroll_controller
                    .step(dt, &collections_handle);
                let v = self.view_back_swipe.step_settle(dt);
                (s, c, v)
            } else {
                (false, false, false)
            };
        let animating =
            reader_animating || scroll_animating || collections_animating || view_swipe_animating;
        if animating {
            self.last_frame = Some(now);
            window.request_animation_frame();
        } else {
            self.last_frame = None;
            self.dt_smoothed = None;
        }
        // Textures that a finished slide just let go of are not drawn this frame, so free them
        // now rather than waiting for a frame that an idle window might never draw.
        if !self.garbage.is_empty() {
            for image in self.garbage.drain(..) {
                let _ = window.drop_image(image);
            }
        }
        self.sync_appearance(window, cx);

        let reading = self.reader.is_some();
        let content = match self.reader.as_ref() {
            Some(reader) => self.render_reader(reader, cx),
            None => self.render_two_pane_shell(window, cx),
        };

        let root_bg = self.colors.background;

        let shutdown_barrier = if self.is_quitting {
            Some(
                div()
                    .id("shutdown-barrier")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .cursor(gpui_kit::CursorStyle::Arrow)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            )
        } else {
            None
        };

        div()
            .key_context(if reading { "Reader" } else { "Library" })
            .track_focus(&self.focus_handle)
            .size_full()
            .overflow_hidden()
            .bg(root_bg)
            .text_color(self.colors.foreground)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if !this.is_quitting && this.search_active {
                        this.deactivate_search(window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, _| {
                if !this.is_quitting && this.overlay.is_none() {
                    window.toggle_fullscreen();
                }
            }))
            .on_action(cx.listener(|this, _: &ImportFiles, _, cx| {
                if !this.is_quitting {
                    this.import_dialog(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ImportFolder, _, cx| {
                if !this.is_quitting {
                    this.import_dialog(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if !this.is_quitting {
                    this.open_settings_window(window, cx);
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.is_quitting && this.overlay.is_none() {
                    this.import_paths(paths.paths().to_vec(), cx);
                }
            }))
            .child(content)
            .children(shutdown_barrier)
    }
}

pub use app::desktop::{
    app_icon, desktop_entry_content, install_desktop_integration, install_desktop_integration_to,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct CliOptions {
    show_help: bool,
    show_version: bool,
    install_desktop: bool,
    uninstall_desktop: bool,
    force: bool,
    vim_override: bool,
    open_paths: Vec<PathBuf>,
}

fn parse_cli_args<I>(args: I) -> CliOptions
where
    I: IntoIterator<Item = String>,
{
    let mut opts = CliOptions::default();
    let mut literal_paths = false;
    for arg in args.into_iter().skip(1) {
        if !literal_paths {
            match arg.as_str() {
                "-h" | "--help" => {
                    opts.show_help = true;
                    continue;
                }
                "-V" | "--version" => {
                    opts.show_version = true;
                    continue;
                }
                "--install-desktop" | "--install-icons" => {
                    opts.install_desktop = true;
                    continue;
                }
                "--uninstall-desktop" => {
                    opts.uninstall_desktop = true;
                    continue;
                }
                "--force" => {
                    opts.force = true;
                    continue;
                }
                "--vim" | "--vim-mode" => {
                    opts.vim_override = true;
                    continue;
                }
                "--" => {
                    literal_paths = true;
                    continue;
                }
                _ => {}
            }
        }
        opts.open_paths.push(PathBuf::from(arg));
    }
    opts
}

fn print_cli_help() {
    println!(
        "yomu {version}\n\
         {desc}\n\n\
         USAGE:\n\
         \tyomu [OPTIONS] [PATHS...]\n\n\
         ARGS:\n\
         \t[PATHS...]            Comic archives (.cbz, .cbr, .zip, .rar) or folders to import\n\n\
         OPTIONS:\n\
         \t-h, --help            Print help information\n\
         \t-V, --version         Print version information\n\
         \t    --vim             Enable Vim navigation mode for this session\n\
         \t    --install-desktop Install XDG .desktop entry and icons to $XDG_DATA_HOME\n\
         \t    --uninstall-desktop\n\
         \t                      Remove XDG .desktop entry and icons from $XDG_DATA_HOME\n\
         \t    --force           Overwrite existing desktop integration files on install",
        version = env!("CARGO_PKG_VERSION"),
        desc = env!("CARGO_PKG_DESCRIPTION"),
    );
}

fn main() {
    let cli = parse_cli_args(std::env::args());

    if cli.show_help {
        print_cli_help();
        return;
    }

    if cli.show_version {
        println!("yomu {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if cli.install_desktop {
        if let Err(err) = app::desktop::install_desktop_integration(cli.force) {
            eprintln!("yomu: desktop installation failed: {err:#}");
            std::process::exit(1);
        }
        return;
    }

    if cli.uninstall_desktop {
        if let Err(err) = app::desktop::uninstall_desktop_integration() {
            eprintln!("yomu: desktop uninstallation failed: {err:#}");
            std::process::exit(1);
        }
        return;
    }

    let vim_cli_override = cli.vim_override;
    let initial_paths: Vec<PathBuf> = cli
        .open_paths
        .into_iter()
        .filter(|path| path.exists())
        .collect();

    // Eagerly initialize the memory budget on application startup before window creation
    // and before entering the GPUI render loop.
    let _ = yomu::pagecache::system_memory_budget();

    application()
        // GPUI Kit icons are SVG asset paths. Without registering this source,
        // custom-rendered toolbar and context-menu icons resolve to empty images.
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(false);
            KitTheme::set_scrollbar_mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling, cx);
            let mut bindings = vec![
                KeyBinding::new("ctrl-o", ImportFiles, Some("Library")),
                KeyBinding::new("ctrl-shift-o", ImportFolder, Some("Library")),
                KeyBinding::new("f11", ToggleFullscreen, None),
                KeyBinding::new("ctrl-b", ToggleSidebar, None),
                KeyBinding::new("ctrl-,", OpenSettings, None),
                KeyBinding::new("ctrl-q", Quit, None),
            ];
            if cfg!(target_os = "macos") {
                bindings.extend([
                    KeyBinding::new("cmd-o", ImportFiles, Some("Library")),
                    KeyBinding::new("cmd-shift-o", ImportFolder, Some("Library")),
                    KeyBinding::new("cmd-b", ToggleSidebar, None),
                    KeyBinding::new("cmd-,", OpenSettings, None),
                    KeyBinding::new("cmd-q", Quit, None),
                ]);
            }
            cx.bind_keys(bindings);

            let yomu_view: Rc<RefCell<Option<gpui_kit::WeakEntity<Yomu>>>> =
                Rc::new(RefCell::new(None));
            let yomu_for_sidebar = yomu_view.clone();
            cx.on_action(move |_: &ToggleSidebar, cx: &mut App| {
                if let Some(view) = yomu_for_sidebar
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                {
                    view.update(cx, |this, cx| {
                        if !this.is_quitting && this.overlay.is_none() {
                            this.toggle_sidebar(cx);
                        }
                    });
                }
            });
            let yomu_for_quit = yomu_view.clone();
            cx.on_action(move |_: &Quit, cx: &mut App| {
                if let Some(view) = yomu_for_quit
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                {
                    view.update(cx, |this, cx| this.request_quit(cx));
                } else {
                    cx.quit();
                }
            });
            let yomu_for_closed = yomu_view.clone();
            cx.on_window_closed(move |cx, _window_id| {
                if cx.windows().is_empty() {
                    *yomu_for_closed.borrow_mut() = None;
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
            let yomu_view_setter = yomu_view.clone();
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Opaque,
                    titlebar: Some(TitlebarOptions {
                        title: Some("yomu".into()),
                        appears_transparent: cfg!(target_os = "macos"),
                        traffic_light_position: if cfg!(target_os = "macos") {
                            Some(point(px(16.), px(18.)))
                        } else {
                            None
                        },
                    }),
                    // Compositors match window rules (Niri, Hyprland, Sway…) on the app id.
                    app_id: Some("yomu".into()),
                    window_min_size: Some(size(px(480.), px(360.))),
                    window_decorations: Some(WindowDecorations::Server),
                    icon: app_icon(),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| Yomu::new(window, cx));
                    *yomu_view_setter.borrow_mut() = Some(view.downgrade());
                    let paths = initial_paths.clone();
                    view.update(cx, |this, cx| {
                        this.vim_cli_override = vim_cli_override;
                        if !paths.is_empty() {
                            this.import_paths(paths, cx);
                        }
                    });
                    let focus = view.read(cx).focus_handle.clone();
                    window.focus(&focus, cx);
                    window.on_window_should_close(cx, {
                        let view = view.clone();
                        move |_window, cx| {
                            let is_quitting = view.read(cx).is_quitting;
                            if !is_quitting {
                                view.update(cx, |this, cx| this.request_quit(cx));
                            }
                            false
                        }
                    });
                    cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
                },
            )
            .expect("failed to open the window");

            cx.activate(true);
        });
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn test_parse_cli_args_flags_and_paths() {
        let opts = parse_cli_args([
            "yomu".into(),
            "--vim".into(),
            "/tmp/a.cbz".into(),
            "--".into(),
            "--weird-name.cbz".into(),
        ]);
        assert!(opts.vim_override);
        assert!(!opts.show_help);
        assert!(!opts.show_version);
        assert_eq!(
            opts.open_paths,
            vec![
                PathBuf::from("/tmp/a.cbz"),
                PathBuf::from("--weird-name.cbz")
            ]
        );
    }

    #[test]
    fn test_parse_cli_args_desktop_commands() {
        let install = parse_cli_args(["yomu".into(), "--install-desktop".into(), "--force".into()]);
        assert!(install.install_desktop);
        assert!(install.force);

        let uninstall = parse_cli_args(["yomu".into(), "--uninstall-desktop".into()]);
        assert!(uninstall.uninstall_desktop);

        let version = parse_cli_args(["yomu".into(), "-V".into()]);
        assert!(version.show_version);

        let help = parse_cli_args(["yomu".into(), "-h".into()]);
        assert!(help.show_help);
    }
}

#[cfg(test)]
mod tests;
