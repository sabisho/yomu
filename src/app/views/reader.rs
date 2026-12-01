//! Reader view presentation adapter.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Empty, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Render, ScrollDelta, ScrollEvent,
    SharedString, WeakEntity, Window, div, point, px, size,
};

use crate::app::{ReaderScrollHandle, WHEEL_LINE, Yomu};
use crate::ui;
use crate::ui::reader::{Reader, WheelParams, lateral_turners, reader_header, viewport_of};
use crate::ui::theme::UiColors;
use yomu::layout::{Arrive, FitMode, PageLayout, ReadingDirection};
use yomu::library::PageSpreadOverride;

#[derive(Clone, PartialEq)]
pub(crate) struct ReaderHeaderState {
    pub book_title: SharedString,
    pub current_page_str: SharedString,
    pub fit_mode: FitMode,
    pub page_layout: PageLayout,
    pub reading_direction: ReadingDirection,
    pub first_page_is_cover: bool,
    pub current_spread_override: PageSpreadOverride,
    pub header_menu_open: bool,
    pub vim_mode: bool,
    pub colors: UiColors,
    pub radius: Pixels,
}

/// Retained view for the autohiding reader header toolbar so scrolling does not rebuild it.
pub(crate) struct ReaderHeaderView {
    yomu: WeakEntity<Yomu>,
    state: Option<ReaderHeaderState>,
}

impl ReaderHeaderView {
    pub(crate) fn new(yomu: WeakEntity<Yomu>) -> Self {
        Self { yomu, state: None }
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> Option<&ReaderHeaderState> {
        self.state.as_ref()
    }
}

impl Render for ReaderHeaderView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state.clone() else {
            return Empty.into_any_element();
        };
        let is_rtl = state.reading_direction.is_rtl();
        let yomu = self.yomu.clone();
        let on_back = {
            let yomu = yomu.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| this.close_book(window, cx));
            }
        };
        let on_set_fit = {
            let yomu = yomu.clone();
            move |mode: FitMode, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| this.set_fit(mode, cx));
            }
        };
        let on_set_layout = {
            let yomu = yomu.clone();
            move |layout: PageLayout, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| this.set_page_layout(layout, cx));
            }
        };
        let on_set_direction = {
            let yomu = yomu.clone();
            move |dir: ReadingDirection, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| this.set_reading_direction(dir, cx));
            }
        };
        let on_toggle_cover = {
            let yomu = yomu.clone();
            move |cover: bool, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| this.set_first_page_is_cover(cover, cx));
            }
        };
        let on_set_spread_override = {
            let yomu = yomu.clone();
            move |override_mode: PageSpreadOverride, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| {
                    this.set_page_spread_override(override_mode, cx);
                });
            }
        };
        let on_turn_left = {
            let yomu = yomu.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| {
                    this.turn_by(is_rtl, 1, Arrive::Start, cx);
                });
            }
        };
        let on_turn_right = {
            let yomu = yomu.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = yomu.update(cx, |this, cx| {
                    this.turn_by(!is_rtl, 1, Arrive::Start, cx);
                });
            }
        };
        let on_menu_open_change = move |bit: u8, open: bool, _: &mut Window, cx: &mut App| {
            let _ = yomu.update(cx, |this, cx| {
                let bit_mask = 1u8 << bit;
                let prev = this.reader_header_menu_mask;
                if open {
                    this.reader_header_menu_mask |= bit_mask;
                } else {
                    this.reader_header_menu_mask &= !bit_mask;
                }
                if this.reader_header_menu_mask != prev {
                    this.sync_reader_chrome(cx);
                    cx.notify();
                }
            });
        };

        reader_header(
            state.book_title,
            state.current_page_str,
            state.fit_mode,
            state.page_layout,
            state.reading_direction,
            state.first_page_is_cover,
            state.current_spread_override,
            state.header_menu_open,
            state.vim_mode,
            state.colors,
            state.radius,
            on_back,
            on_set_fit,
            on_set_layout,
            on_set_direction,
            on_toggle_cover,
            on_set_spread_override,
            on_turn_left,
            on_turn_right,
            on_menu_open_change,
        )
        .into_any_element()
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct ReaderTurnersState {
    pub colors: UiColors,
    pub radius: Pixels,
    pub is_rtl: bool,
    pub vim_mode: bool,
}

/// Retained view for the lateral page-turn chevrons in paged mode.
pub(crate) struct ReaderTurnersView {
    yomu: WeakEntity<Yomu>,
    state: Option<ReaderTurnersState>,
}

impl ReaderTurnersView {
    pub(crate) fn new(yomu: WeakEntity<Yomu>) -> Self {
        Self { yomu, state: None }
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> Option<&ReaderTurnersState> {
        self.state.as_ref()
    }
}

impl Render for ReaderTurnersView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state.clone() else {
            return Empty.into_any_element();
        };
        let is_rtl = state.is_rtl;
        let yomu_left = self.yomu.clone();
        let on_left = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = yomu_left.update(cx, |this, cx| {
                this.turn_by(is_rtl, 1, Arrive::Start, cx);
            });
        };
        let yomu_right = self.yomu.clone();
        let on_right = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = yomu_right.update(cx, |this, cx| {
                this.turn_by(!is_rtl, 1, Arrive::Start, cx);
            });
        };
        let (left_chevron, right_chevron) = lateral_turners(
            state.colors,
            state.radius,
            is_rtl,
            state.vim_mode,
            on_left,
            on_right,
        );
        div()
            .absolute()
            .inset_0()
            .child(left_chevron)
            .child(right_chevron)
            .into_any_element()
    }
}

impl Yomu {
    /// Synchronizes the retained reader chrome views only when their displayed properties change.
    pub(crate) fn sync_reader_chrome(&self, cx: &mut App) {
        let Some(reader) = self.reader.as_ref() else {
            self.reader_header_view.update(cx, |view, cx| {
                if view.state.take().is_some() {
                    cx.notify();
                }
            });
            self.reader_turners_view.update(cx, |view, cx| {
                if view.state.take().is_some() {
                    cx.notify();
                }
            });
            return;
        };
        let header_state = ReaderHeaderState {
            book_title: reader.book_title.clone(),
            current_page_str: reader.current_page_str(),
            fit_mode: reader.fit,
            page_layout: reader.page_layout,
            reading_direction: reader.reading_direction,
            first_page_is_cover: reader.first_page_is_cover,
            current_spread_override: reader.current_spread_override(),
            header_menu_open: self.reader_header_menu_mask != 0,
            vim_mode: self.is_vim_enabled(),
            colors: self.colors,
            radius: px(self.radius_px()),
        };
        self.reader_header_view.update(cx, |view, cx| {
            if view.state.as_ref() != Some(&header_state) {
                view.state = Some(header_state);
                cx.notify();
            }
        });

        let turners_state = (!reader.continuous).then(|| ReaderTurnersState {
            colors: self.colors,
            radius: px(self.radius_px()),
            is_rtl: reader.reading_direction.is_rtl(),
            vim_mode: self.is_vim_enabled(),
        });
        self.reader_turners_view.update(cx, |view, cx| {
            if view.state != turners_state {
                view.state = turners_state;
                cx.notify();
            }
        });
    }

    pub(crate) fn render_reader(&self, reader: &Reader, cx: &mut Context<Self>) -> AnyElement {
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
            hud: self.hud.clone(),
            scroll_handle: reader_scroll_handle.as_ref(),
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

        let top_bar = self.reader_header_view.clone().into_any_element();
        let turners =
            (!reader.continuous).then(|| self.reader_turners_view.clone().into_any_element());

        ui::reader::render_reader(
            props,
            top_bar,
            turners,
            on_mouse_down,
            on_mouse_move,
            on_mouse_up,
            on_scroll,
            on_pinch,
        )
    }
}
