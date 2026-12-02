//! Two-pane application shell, sidebar/toolbar adapters, and main view layout.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{ScrollBounce, ScrollBounceMotion};
use gpui_kit::component::breadcrumb::{Breadcrumb, BreadcrumbItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::sidebar::{SidebarItem, SidebarMenuItem};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{Icon, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Decorations, ElementId, MouseButton, ScrollEvent, SharedString, Window,
    div, px,
};

use crate::app::state::Yomu;
use crate::ui;

impl Yomu {
    pub(crate) fn render_two_pane_shell(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = self.colors;
        let radius = px(self.radius_px());
        let yomu = cx.entity();

        let auto_collapse = Self::is_narrow_window(window);
        self.narrow_window = auto_collapse;
        if !auto_collapse {
            self.narrow_sidebar_open = false;
        }
        let narrow_sidebar_exclusive = auto_collapse && self.narrow_sidebar_open;
        let is_collapsed = if auto_collapse {
            !self.narrow_sidebar_open
        } else {
            self.sidebar_collapsed
        };
        let sidebar_width = if narrow_sidebar_exclusive {
            window.viewport_size().width
        } else {
            (window.viewport_size().width * 0.20)
                .max(px(210.))
                .min(px(290.))
        };

        // 1. Sidebar Props & Virtualized Collections List
        let continue_reading_count = self.continue_reading_count();
        let all_manga_count = self.library.books().len();
        let collection_sort = self.library.settings().collection_sort;
        let vp_h = f32::from(window.viewport_size().height);
        let collections_max_h = (vp_h - 321.0).max(96.0);

        let collections_list = if !is_collapsed {
            let cached = self.ensure_sidebar_collections_cache();
            if cached.entries.is_empty() {
                None
            } else {
                let collections_scroll = &self.collections_scroll;
                let item_sizes = cached.item_sizes.clone();
                let list_view = v_virtual_list(
                    yomu.clone(),
                    "sidebar-collections-list",
                    item_sizes,
                    move |this, visible_range, window, cx| {
                        let cached = this.ensure_sidebar_collections_cache();
                        let yomu = cx.entity();
                        let open_group = this.open_group.as_deref();
                        let mut rows = Vec::with_capacity(visible_range.len());

                        for ix in visible_range {
                            let Some(entry) = cached.entries.get(ix) else {
                                continue;
                            };
                            let is_active = open_group == Some(entry.key.as_ref());
                            let key = Arc::clone(&entry.key);
                            let name = Arc::clone(&entry.name);
                            let yomu_click = yomu.clone();
                            let yomu_menu = yomu.clone();
                            let key_menu = Arc::clone(&entry.key);
                            let name_menu = Arc::clone(&entry.name);
                            let count_badge = entry.count_badge.clone();
                            let row_id = ElementId::from((
                                "sidebar-collection",
                                yomu::util::fnv1a(entry.key.as_bytes()),
                            ));

                            let item = SidebarMenuItem::new(entry.name_shared.clone())
                                .icon(Icon::new(IconName::Folder).size(px(16.)))
                                .active(is_active)
                                .suffix(move |_, _| {
                                    ui::components::stat_badge_label(count_badge.clone(), is_active)
                                })
                                .on_click(move |_, _, cx| {
                                    yomu_click.update(cx, |this, cx| {
                                        this.narrow_sidebar_open = false;
                                        this.enter_group_named(
                                            key.to_string(),
                                            name.to_string(),
                                            cx,
                                        );
                                    });
                                })
                                .context_menu(move |menu, _window, cx| {
                                    let yomu_inner = yomu_menu.clone();
                                    yomu_menu.update(cx, |this, cx| {
                                        this.build_group_context_menu(
                                            &key_menu, &name_menu, menu, yomu_inner, cx,
                                        )
                                    })
                                })
                                .render(row_id, window, cx)
                                .into_any_element();

                            rows.push(
                                div()
                                    .w_full()
                                    .h(px(32.))
                                    .pb_1()
                                    .pr_2p5()
                                    .debug_selector(move || format!("sidebar-collection-{ix}"))
                                    .child(item)
                                    .into_any_element(),
                            );
                        }

                        rows
                    },
                )
                .track_scroll(collections_scroll);

                Some(
                    div()
                        .id("sidebar-collections-scroll-host")
                        .size_full()
                        .relative()
                        .overflow_hidden()
                        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                            if this.overlay.is_none() {
                                this.handle_ui_scroll(event, true, cx);
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, _| {
                                this.collections_scroll_controller.cancel_inertia();
                            }),
                        )
                        .child(
                            ScrollBounce::new(
                                "sidebar-collections-bounce",
                                collections_scroll,
                                list_view,
                            )
                            .enabled(true)
                            .scroll_wheel(false)
                            .motion(
                                ScrollBounceMotion::default()
                                    .with_tracking(0.14)
                                    .with_response(std::time::Duration::from_millis(360))
                                    .with_max_stretch(44.0),
                            ),
                        )
                        .vertical_scrollbar(collections_scroll)
                        .into_any_element(),
                )
            }
        } else {
            None
        };

        let sidebar_props = ui::sidebar::SidebarProps {
            collapsed: is_collapsed,
            width: sidebar_width,
            show_narrow_close: narrow_sidebar_exclusive,
            current_section: self.active_section,
            continue_reading_count,
            all_manga_count,
            collection_sort,
            collections_list,
            collections_max_h,
            colors,
            radius,
            logo: crate::app::desktop::app_logo_image(),
        };

        let sidebar = ui::sidebar::render_sidebar(
            sidebar_props,
            {
                let yomu = yomu.clone();
                move |sec, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.narrow_sidebar_open = false;
                        let view = match sec {
                            ui::sidebar::SidebarSection::ContinueReading => {
                                ui::sidebar::MainView::ContinueReading
                            }
                            ui::sidebar::SidebarSection::AllManga => {
                                ui::sidebar::MainView::AllManga
                            }
                        };
                        this.navigate_to(view, cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |sort, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_collection_sort(sort, cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |_, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.narrow_sidebar_open = false;
                        this.open_settings_window(window, cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.narrow_sidebar_open = false;
                        this.import_dialog(false, cx);
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.narrow_sidebar_open = false;
                        this.import_dialog(true, cx);
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.narrow_sidebar_open = false;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    });
                }
            },
        );

        // 2. Toolbar Props
        let is_client_decorated = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. });
        let is_library_view = matches!(self.active_view, ui::sidebar::MainView::AllManga);
        let show_search = is_library_view;
        let show_grouping = is_library_view;
        let show_view_switches = is_library_view;
        let show_sort = is_library_view;

        let (view_title, item_count): (Option<SharedString>, Option<SharedString>) =
            match &self.active_view {
                ui::sidebar::MainView::AllManga => {
                    if let Some(open_key) = &self.open_group {
                        let title = self
                            .nav_history
                            .get(self.nav_history_idx)
                            .and_then(|destination| match destination {
                                crate::app::state::NavDestination::Group { key, name }
                                    if key == open_key =>
                                {
                                    Some(name.clone())
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| open_key.clone());
                        let count = self.current_view_group_count();
                        (
                            Some(SharedString::from(title)),
                            Some(SharedString::from(format!(
                                "{} {}",
                                count,
                                if count == 1 { "volume" } else { "volumes" }
                            ))),
                        )
                    } else {
                        let count = all_manga_count;
                        (
                            Some(SharedString::from("All Manga")),
                            Some(SharedString::from(format!(
                                "{} {}",
                                count,
                                if count == 1 { "item" } else { "items" }
                            ))),
                        )
                    }
                }
                ui::sidebar::MainView::ContinueReading => {
                    let count = continue_reading_count;
                    (
                        Some(SharedString::from("Continue Reading")),
                        Some(SharedString::from(format!("{} in progress", count))),
                    )
                }
                ui::sidebar::MainView::Details(id) => {
                    let title = self
                        .library
                        .get(id)
                        .map(|b| b.title.clone())
                        .unwrap_or_else(|| "Manga Details".to_string());
                    (Some(SharedString::from(title)), None)
                }
            };

        let is_all_selected = if self.selection.is_empty() {
            false
        } else {
            let current_order = self.current_view_order_shared();
            self.selection.is_all_selected(&current_order)
        };

        let in_details = matches!(self.active_view, ui::sidebar::MainView::Details(_));
        let search_input = self.search_input.as_ref();
        let toolbar_props = ui::toolbar::MainToolbarProps {
            can_go_back: self.open_group.is_some() || in_details,
            sidebar_collapsed: is_collapsed,
            is_scrolled: self.is_current_view_scrolled(),
            show_search,
            search_input,
            show_view_switches,
            is_grid_mode: self.view_mode_grid,
            show_grouping,
            is_group_series: self.library.settings().group_series,
            show_sort,
            sort_by: self.library.settings().sort_by,
            sort_direction: self.library.settings().sort_direction,
            is_client_decorated,
            selection_count: self.selection.len(),
            is_all_selected,
            on_select_all: Some(Rc::new({
                let yomu = yomu.clone();
                move |_, _, cx| yomu.update(cx, |this, cx| this.select_all(cx))
            })),
            on_unselect_all: Some(Rc::new({
                let yomu = yomu.clone();
                move |_, _, cx| yomu.update(cx, |this, cx| this.unselect_all(cx))
            })),
            on_remove_selected: Some(Rc::new({
                let yomu = yomu.clone();
                move |_, window, cx| {
                    yomu.update(cx, |this, cx| this.request_remove_selected(window, cx))
                }
            })),
            on_cancel_selection: Some(Rc::new({
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.selection.clear();
                        cx.notify();
                    })
                }
            })),
            colors,
            radius,
        };

        let toolbar = ui::toolbar::render_main_toolbar(
            toolbar_props,
            {
                let yomu = yomu.clone();
                move |_, window, cx| {
                    yomu.update(cx, |this, cx| {
                        this.toggle_sidebar(cx);
                        window.focus(&this.focus_handle, cx);
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        if matches!(this.active_view, ui::sidebar::MainView::Details(_)) {
                            this.navigate_back(cx);
                        } else {
                            this.exit_group(cx);
                        }
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |grid, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.view_mode_grid = grid;
                        this.library.settings_mut().view_mode_grid = grid;
                        this.save_library(cx);
                        cx.notify();
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |group, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.toggle_group_series(group, cx);
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |by, dir, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.set_sort_mode(by, dir, cx);
                    })
                }
            },
            {
                let yomu = yomu.clone();
                Some(Rc::new(move |_, _, cx| {
                    yomu.update(cx, |this, cx| this.request_quit(cx));
                }))
            },
        );

        let status_detail = if !is_library_view || self.selection.is_empty() {
            item_count
        } else {
            Some(SharedString::from(format!(
                "{} selected",
                self.selection.len()
            )))
        };
        let status_left: AnyElement = match &self.active_view {
            ui::sidebar::MainView::AllManga if self.open_group.is_some() => {
                let yomu_exit = yomu.clone();
                let group_label = view_title.clone().unwrap_or_default();
                Breadcrumb::new()
                    .text_xs()
                    .child(BreadcrumbItem::new("All Manga").on_click(move |_, _, cx| {
                        yomu_exit.update(cx, |this, cx| this.exit_group(cx));
                    }))
                    .child(BreadcrumbItem::new(group_label))
                    .into_any_element()
            }
            ui::sidebar::MainView::Details(_) => {
                let yomu_back = yomu.clone();
                let section_label = match self.active_section {
                    ui::sidebar::SidebarSection::ContinueReading => "Continue Reading",
                    ui::sidebar::SidebarSection::AllManga => "All Manga",
                };
                let title = view_title.clone().unwrap_or_default();
                Breadcrumb::new()
                    .text_xs()
                    .child(
                        BreadcrumbItem::new(section_label).on_click(move |_, _, cx| {
                            yomu_back.update(cx, |this, cx| this.navigate_back(cx));
                        }),
                    )
                    .child(BreadcrumbItem::new(title))
                    .into_any_element()
            }
            _ => div()
                .child(view_title.unwrap_or_default())
                .into_any_element(),
        };

        let status_bar = self.library.settings().show_status_bar.then(|| {
            div()
                .debug_selector(|| "main-status-bar".into())
                .w_full()
                .flex_shrink_0()
                .child(
                    StatusBar::new()
                        .left(
                            div()
                                .debug_selector(|| "status-view-title".into())
                                .min_w_0()
                                .truncate()
                                .text_color(colors.foreground)
                                .child(status_left),
                        )
                        .when_some(status_detail, |bar, detail| {
                            bar.right(
                                div()
                                    .debug_selector(|| "status-detail".into())
                                    .truncate()
                                    .child(detail),
                            )
                        }),
                )
        });

        // 3. Main Content
        let content: AnyElement = match &self.active_view {
            ui::sidebar::MainView::ContinueReading => self.render_continue_reading_view(window, cx),
            ui::sidebar::MainView::AllManga => self.render_all_manga_view(window, cx),
            ui::sidebar::MainView::Details(book_id) => {
                let id = book_id.clone();
                self.render_details_screen(&id, window, cx)
            }
        };

        let (view_prefix, view_sub) = match &self.active_view {
            ui::sidebar::MainView::ContinueReading => ("main-view-fade", "continue-reading"),
            ui::sidebar::MainView::AllManga => match self.open_group.as_deref() {
                Some(group) => ("main-view-group-fade", group),
                None => ("main-view-fade", "all-manga"),
            },
            ui::sidebar::MainView::Details(book_id) => ("main-view-details-fade", book_id.as_str()),
        };
        let view_duration = std::time::Duration::from_millis(140);
        let swipe_x = if self.can_pop_main_view() {
            self.view_back_swipe.offset_x().max(0.0)
        } else {
            0.0
        };
        let animated_content = gpui_kit::base::animation::EffectTransition::new(view_duration)
            .ease(gpui_kit::base::animation::ease_out_cubic)
            .fade(0.9, 1.0)
            .apply(
                div()
                    .size_full()
                    .when(swipe_x > 0.01, |d| d.relative().left(px(swipe_x)))
                    .child(content),
                (gpui_kit::ElementId::from(view_prefix), view_sub),
            );

        gpui_kit::image_cache(self.cover_cache.clone())
            .size_full()
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_row()
                    .bg(colors.background)
                    .child(sidebar)
                    .when(!narrow_sidebar_exclusive, |shell| {
                        shell.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .child(toolbar)
                                .child(
                                    div()
                                        .id("main-view-content")
                                        .debug_selector(|| "main-view-content".into())
                                        .flex_1()
                                        .min_w_0()
                                        .min_h_0()
                                        .overflow_hidden()
                                        .on_scroll(cx.listener(
                                            |this, event: &ScrollEvent, window, cx| {
                                                let discrete = matches!(
                                                    event.delta,
                                                    gpui_kit::ScrollDelta::Lines(_)
                                                );
                                                if !discrete
                                                    && this.overlay.is_none()
                                                    && this.can_pop_main_view()
                                                {
                                                    let delta = event
                                                        .delta
                                                        .pixel_delta(px(crate::WHEEL_LINE));
                                                    let dx = f32::from(delta.x);
                                                    let dy = f32::from(delta.y);
                                                    let vp_w =
                                                        f32::from(window.viewport_size().width)
                                                            .max(1.0);
                                                    let now = std::time::Instant::now();
                                                    if event.touch_phase
                                                        == gpui_kit::TouchPhase::Started
                                                        || event.touch_phase
                                                            == gpui_kit::TouchPhase::Cancelled
                                                    {
                                                        this.view_back_swipe.reset();
                                                    } else if event.touch_phase
                                                        == gpui_kit::TouchPhase::Ended
                                                    {
                                                        if this.view_back_swipe.is_active() {
                                                            let rel = this
                                                                .view_back_swipe
                                                                .release(vp_w, false, true);
                                                            this.apply_view_back_swipe_release(
                                                                rel, cx,
                                                            );
                                                        }
                                                        return;
                                                    } else if dx.abs() > 0.001
                                                        && this.view_back_swipe.feed_drag(
                                                            now, dx, dy, false, true, vp_w,
                                                        )
                                                    {
                                                        if !cfg!(target_os = "macos")
                                                            && this
                                                                .view_back_swipe
                                                                .is_awaiting_release()
                                                        {
                                                            this.schedule_view_back_swipe_release_check(
                                                                vp_w, cx,
                                                            );
                                                        }
                                                        cx.notify();
                                                        return;
                                                    }
                                                    if this.view_back_swipe.is_active() {
                                                        return;
                                                    }
                                                }
                                                if this.overlay.is_none() {
                                                    this.handle_ui_scroll(event, false, cx);
                                                }
                                            },
                                        ))
                                        .capture_pinch(cx.listener(
                                            |this, event: &gpui_kit::PinchEvent, _, cx| {
                                                if this.overlay.is_none()
                                                    && matches!(
                                                        this.active_view,
                                                        ui::sidebar::MainView::AllManga
                                                    )
                                                {
                                                    this.on_library_pinch(
                                                        event.delta,
                                                        event.phase,
                                                        cx,
                                                    );
                                                }
                                            },
                                        ))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, _| {
                                                this.library_scroll_controller.cancel_inertia();
                                            }),
                                        )
                                        .child(animated_content),
                                )
                                .when_some(status_bar, |pane, status_bar| pane.child(status_bar)),
                        )
                    }),
            )
            .into_any_element()
    }

    fn can_pop_main_view(&self) -> bool {
        matches!(self.active_view, ui::sidebar::MainView::Details(_))
            || (matches!(self.active_view, ui::sidebar::MainView::AllManga)
                && self.open_group.is_some())
    }

    fn pop_main_view(&mut self, cx: &mut Context<Self>) {
        self.view_back_swipe.reset();
        match self.active_view {
            ui::sidebar::MainView::Details(_) => {
                self.navigate_back(cx);
            }
            ui::sidebar::MainView::AllManga if self.open_group.is_some() => {
                self.exit_group(cx);
            }
            _ => {}
        }
    }

    fn apply_view_back_swipe_release(
        &mut self,
        release: yomu::motion::SwipeRelease,
        cx: &mut Context<Self>,
    ) {
        match release {
            yomu::motion::SwipeRelease::None => {}
            yomu::motion::SwipeRelease::SnapBack => {
                cx.notify();
            }
            yomu::motion::SwipeRelease::Commit { swiped_left, .. } => {
                if !swiped_left {
                    self.pop_main_view(cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    fn schedule_view_back_swipe_release_check(&mut self, vp_w: f32, cx: &mut Context<Self>) {
        if self.view_back_swipe_timer_active {
            return;
        }
        self.view_back_swipe_timer_active = true;
        cx.spawn(async move |this, cx| {
            let mut wait = yomu::motion::SWIPE_RELEASE_TIMEOUT;
            loop {
                cx.background_executor().timer(wait).await;
                let mut next_wait = None;
                let updated = this.update(cx, |this, cx| {
                    if this.is_quitting {
                        this.view_back_swipe_timer_active = false;
                        return;
                    }
                    let now = std::time::Instant::now();
                    if let Some(remaining) = this.view_back_swipe.remaining_release_timeout(now)
                        && !remaining.is_zero()
                    {
                        next_wait = Some(remaining);
                        return;
                    }
                    this.view_back_swipe_timer_active = false;
                    let can_pop = this.can_pop_main_view();
                    let rel = this
                        .view_back_swipe
                        .check_release_timeout(now, vp_w, false, can_pop);
                    this.apply_view_back_swipe_release(rel, cx);
                });
                if updated.is_err() {
                    break;
                }
                match next_wait {
                    Some(rem) => wait = rem,
                    None => break,
                }
            }
        })
        .detach();
    }
}
