//! Reader state, visual presentation, continuous vertical layout, page transitions, and inertial scroll management.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::assets::IconName;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::{ScrollableElement, ScrollbarHandle};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::toolbar::{Toolbar, ToolbarGroup};
use gpui_kit::component::{Icon, Side as MenuSide, Sizable, Size as ComponentSize};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Div, FontWeight, InteractiveElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PinchEvent, Pixels, Point,
    RenderImage, ScrollEvent, SharedString, Size, Stateful, Styled, TouchPhase, Window, div, img,
    point, px, relative, size,
};
use yomu::{
    layout::{self, FitMode, PageLayout, ReadingDirection, Viewport},
    library::PageSpreadOverride,
};

use super::components::{
    CONTROL_HEIGHT_TOOLBAR, ICON_SIZE_LARGE, SPACE_MD, SPACE_SM, TOOLBAR_HEIGHT, button_radius,
    control_icon, pill, toolbar_icon_button, with_alpha,
};
use super::theme::UiColors;

type ReaderClickCallback = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn viewport_of(window: &Window) -> Viewport {
    let size = window.viewport_size();
    Viewport {
        width: f32::from(size.width),
        height: f32::from(size.height),
        scale: window.scale_factor(),
    }
}

/// A decoded page, drawn at a size we compute ourselves (see `layout`).
pub struct Page {
    pub image: Arc<RenderImage>,
    /// Dimensions of the original image, which is what fit modes are computed from.
    pub orig: (u32, u32),
    /// Decode tier (longest side in pixels) this image was made at.
    pub tier: u32,
    /// Memory the decoded pixels take (BGRA), for the cache budget.
    pub bytes: u64,
}

/// Secondary page for dual-page spreads that is sliding out during a page turn.
#[derive(Clone)]
pub struct OutgoingSecond {
    pub image: Arc<RenderImage>,
    pub display: (f32, f32),
    pub origin: (f32, f32),
}

/// The page (or spread) that is sliding out during a page turn, frozen as it was when the turn began.
#[derive(Clone)]
pub struct Outgoing {
    pub image: Arc<RenderImage>,
    pub display: (f32, f32),
    pub origin: (f32, f32),
    pub second: Option<OutgoingSecond>,
}

#[derive(Clone, Copy)]
pub struct Drag {
    pub start: (f32, f32),
    pub off0: (f32, f32),
    pub moved: bool,
    pub last_at: (f32, f32),
}

#[derive(Clone, Copy, Debug)]
pub struct WheelParams {
    pub delta: (f32, f32),
    pub zoom: bool,
    pub at: (f32, f32),
    pub discrete: bool,
    pub touch_phase: TouchPhase,
    pub vp: Viewport,
}

impl WheelParams {
    pub const fn new(
        delta: (f32, f32),
        zoom: bool,
        at: (f32, f32),
        discrete: bool,
        touch_phase: TouchPhase,
        vp: Viewport,
    ) -> Self {
        Self {
            delta,
            zoom,
            at,
            discrete,
            touch_phase,
            vp,
        }
    }
}

pub struct ReaderSyncOutcome {
    pub animating: bool,
    pub progress_changed: bool,
}

/// Scrollbar handle synchronizing GPUI vertical scrollbar dragging with continuous reader scroll offset.
#[derive(Clone)]
pub struct ReaderScrollHandle {
    pub bounds: Bounds<Pixels>,
    pub offset_y: f32,
    pub content_height: f32,
    pub sync: Rc<Cell<Option<f32>>>,
    pub max_offset: f32,
}

impl ScrollbarHandle for ReaderScrollHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), px(-self.offset_y))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let target_y = (-f32::from(offset.y)).clamp(0.0, self.max_offset);
        self.sync.set(Some(target_y));
    }

    fn content_size(&self) -> Size<Pixels> {
        size(
            self.bounds.size.width,
            px(self.content_height.max(f32::from(self.bounds.size.height))),
        )
    }
}

/// One page image at an exact position and size.
pub fn page_layer(
    image: &Arc<RenderImage>,
    left: f32,
    top: f32,
    display: (f32, f32),
) -> AnyElement {
    img(image.clone())
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(display.0))
        .h(px(display.1))
        .object_fit(ObjectFit::Fill)
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContinuousCanvasState {
    Loading,
    Empty,
    Pages,
}

fn continuous_canvas_state(reader: &Reader) -> ContinuousCanvasState {
    if reader.pages.is_none() {
        ContinuousCanvasState::Loading
    } else if reader.total == 0 {
        ContinuousCanvasState::Empty
    } else {
        ContinuousCanvasState::Pages
    }
}

fn reader_loading(colors: UiColors) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .child(
            Spinner::new()
                .with_size(ComponentSize::Medium)
                .color(colors.accent),
        )
        .child(Label::new("Opening…").text_sm().text_color(colors.muted))
        .into_any_element()
}

fn reader_error(message: impl Into<SharedString>, _colors: UiColors) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p_4()
        .child(
            Alert::error("reader-error", message.into())
                .title("Reader Error")
                .max_w(px(420.)),
        )
        .into_any_element()
}

fn reader_page_error(
    message: impl Into<SharedString>,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    colors: UiColors,
) -> AnyElement {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p_4()
        .bg(colors.surface)
        .child(
            Alert::error("reader-page-error", message.into())
                .title("Page Error")
                .max_w(px((width - 32.0).max(120.0))),
        )
        .into_any_element()
}

/// Returns the `(left_tooltip, right_tooltip)` pair for page-turn buttons in
/// `reader_header` and `lateral_turners`, respecting RTL direction and `vim_mode`.
pub fn page_turn_tooltips(is_rtl: bool, vim_mode: bool) -> (&'static str, &'static str) {
    match (is_rtl, vim_mode) {
        (true, true) => ("Next page (Left or J)", "Previous page (Right or K)"),
        (false, true) => ("Previous page (Left or K)", "Next page (Right or J)"),
        (true, false) => ("Next page (Left)", "Previous page (Right)"),
        (false, false) => ("Previous page (Left)", "Next page (Right)"),
    }
}

/// Autohiding top navigation and header overlay for the reader canvas.
#[allow(clippy::too_many_arguments)]
pub fn reader_header(
    book_title: SharedString,
    current_page_str: SharedString,
    fit_mode: FitMode,
    page_layout: PageLayout,
    reading_direction: ReadingDirection,
    first_page_is_cover: bool,
    current_spread_override: PageSpreadOverride,
    header_menu_open: bool,
    vim_mode: bool,
    colors: UiColors,
    radius: Pixels,
    on_back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_set_fit: impl Fn(FitMode, &mut Window, &mut App) + 'static,
    on_set_layout: impl Fn(PageLayout, &mut Window, &mut App) + 'static,
    on_set_direction: impl Fn(ReadingDirection, &mut Window, &mut App) + 'static,
    on_toggle_cover: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_set_spread_override: impl Fn(PageSpreadOverride, &mut Window, &mut App) + 'static,
    on_turn_prev: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_turn_next: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_menu_open_change: impl Fn(u8, bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let btn_radius = button_radius(radius, CONTROL_HEIGHT_TOOLBAR);
    let on_set_fit = Rc::new(on_set_fit);
    let on_set_layout = Rc::new(on_set_layout);
    let on_set_direction = Rc::new(on_set_direction);
    let on_toggle_cover = Rc::new(on_toggle_cover);
    let on_set_spread_override = Rc::new(on_set_spread_override);
    let on_menu_open_change = Rc::new(on_menu_open_change);
    div()
        .id("reader-top-hover-area")
        .group("reader-top")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(56.))
        .child(
            div()
                .when(header_menu_open, |s| s.opacity(1.0))
                .when(!header_menu_open, |s| {
                    s.opacity(0.0).group_hover("reader-top", |s| s.opacity(1.0))
                })
                .w_full()
                .h(TOOLBAR_HEIGHT)
                .px_4()
                .bg(with_alpha(colors.background, 0.92))
                .border_b_1()
                .border_color(with_alpha(colors.border, 0.5))
                .shadow_lg()
                .flex()
                .items_center()
                .child(
                    Toolbar::new("reader-toolbar")
                        .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                        .w_full()
                        .h_full()
                        .p_0()
                        .justify_between()
                        .content(
                            ToolbarGroup::new("reader-nav-group")
                                .label("Navigation")
                                .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                .items_center()
                                .gap(SPACE_MD)
                                .child(
                                    Button::new("reader-back-btn")
                                        .ghost()
                                        .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                        .icon(control_icon(IconName::ArrowLeft))
                                        .rounded(ButtonRounded::Size(btn_radius))
                                        .label("Library")
                                        .tooltip("Back to library (Esc)")
                                        .accessibility_label("Back to library (Esc)")
                                        .on_click(move |event, window, cx| {
                                            on_back(event, window, cx);
                                        }),
                                )
                                .content(
                                    Label::new(book_title)
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors.foreground)
                                        .truncate()
                                        .max_w(px(280.)),
                                ),
                        )
                        .content({
                            let (prev_tooltip, next_tooltip) =
                                page_turn_tooltips(reading_direction.is_rtl(), vim_mode);
                            ToolbarGroup::new("reader-page-group")
                                .label("Page Navigation")
                                .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                .items_center()
                                .gap(SPACE_SM)
                                .child(toolbar_icon_button(
                                    "reader-header-prev-btn",
                                    IconName::ChevronLeft,
                                    prev_tooltip,
                                    radius,
                                    move |event, window, cx| {
                                        on_turn_prev(event, window, cx);
                                    },
                                ))
                                .content(
                                    Tag::secondary().rounded(btn_radius).child(current_page_str),
                                )
                                .child(toolbar_icon_button(
                                    "reader-header-next-btn",
                                    IconName::ChevronRight,
                                    next_tooltip,
                                    radius,
                                    move |event, window, cx| {
                                        on_turn_next(event, window, cx);
                                    },
                                ))
                        })
                        .content(
                            ToolbarGroup::new("reader-view-group")
                                .label("View Controls")
                                .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                .items_center()
                                .gap(SPACE_SM)
                                .content(
                                    Button::new("reader-layout-toggle")
                                        .ghost()
                                        .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                        .rounded(ButtonRounded::Size(btn_radius))
                                        .dropdown_caret(true)
                                        .tooltip("Page layout & reading direction")
                                        .accessibility_label(match page_layout {
                                            PageLayout::Single => "Page layout: Single Page",
                                            PageLayout::Double => "Page layout: Double Page",
                                        })
                                        .label(page_layout.label())
                                        .dropdown_menu_with_anchor(Anchor::TopRight, {
                                            let on_set_layout = on_set_layout.clone();
                                            let on_set_direction = on_set_direction.clone();
                                            let on_toggle_cover = on_toggle_cover.clone();
                                            move |mut menu, _, _| {
                                                menu =
                                                    menu.check_side(MenuSide::Left).min_w(px(180.));
                                                for &layout in &PageLayout::ALL {
                                                    let on_set_layout = on_set_layout.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(layout.label())
                                                            .checked(layout == page_layout)
                                                            .on_click(move |_, window, cx| {
                                                                on_set_layout(layout, window, cx);
                                                            }),
                                                    );
                                                }
                                                menu = menu.item(PopupMenuItem::separator());
                                                for &dir in &ReadingDirection::ALL {
                                                    let on_set_direction = on_set_direction.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(dir.label())
                                                            .checked(dir == reading_direction)
                                                            .on_click(move |_, window, cx| {
                                                                on_set_direction(dir, window, cx);
                                                            }),
                                                    );
                                                }
                                                menu = menu.item(PopupMenuItem::separator());
                                                let on_toggle_cover = on_toggle_cover.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new("First Page as Cover")
                                                        .checked(first_page_is_cover)
                                                        .on_click(move |_, window, cx| {
                                                            on_toggle_cover(
                                                                !first_page_is_cover,
                                                                window,
                                                                cx,
                                                            );
                                                        }),
                                                );
                                                menu = menu.item(PopupMenuItem::separator());
                                                for &ov in &PageSpreadOverride::ALL {
                                                    let on_set_spread_override =
                                                        on_set_spread_override.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(match ov {
                                                            PageSpreadOverride::Auto => {
                                                                "Page: Auto Detection"
                                                            }
                                                            PageSpreadOverride::ForceSingle => {
                                                                "Page: Force Single"
                                                            }
                                                            PageSpreadOverride::ForceSpread => {
                                                                "Page: Force Spread"
                                                            }
                                                        })
                                                        .checked(ov == current_spread_override)
                                                        .on_click(move |_, window, cx| {
                                                            on_set_spread_override(ov, window, cx);
                                                        }),
                                                    );
                                                }
                                                menu
                                            }
                                        })
                                        .on_open_change({
                                            let on_menu_open_change = on_menu_open_change.clone();
                                            move |open, window, cx| {
                                                on_menu_open_change(0, *open, window, cx)
                                            }
                                        }),
                                )
                                .content(
                                    Button::new("reader-fit-toggle")
                                        .ghost()
                                        .with_size(ComponentSize::Size(CONTROL_HEIGHT_TOOLBAR))
                                        .rounded(ButtonRounded::Size(btn_radius))
                                        .dropdown_caret(true)
                                        .tooltip("Fit mode (Tab)")
                                        .accessibility_label(match fit_mode {
                                            FitMode::Page => "Fit mode: Fit Page",
                                            FitMode::Width => "Fit mode: Fit Width",
                                            FitMode::Height => "Fit mode: Fit Height",
                                            FitMode::Original => "Fit mode: Original",
                                        })
                                        .label(fit_mode.label())
                                        .dropdown_menu_with_anchor(Anchor::TopRight, {
                                            let on_set_fit = on_set_fit.clone();
                                            move |mut menu, _, _| {
                                                menu =
                                                    menu.check_side(MenuSide::Left).min_w(px(140.));
                                                let options = [
                                                    FitMode::Page,
                                                    FitMode::Width,
                                                    FitMode::Height,
                                                    FitMode::Original,
                                                ];
                                                for &mode in &options {
                                                    let on_set_fit = on_set_fit.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(mode.label())
                                                            .checked(mode == fit_mode)
                                                            .on_click(move |_, window, cx| {
                                                                on_set_fit(mode, window, cx);
                                                            }),
                                                    );
                                                }
                                                menu
                                            }
                                        })
                                        .on_open_change({
                                            let on_menu_open_change = on_menu_open_change.clone();
                                            move |open, window, cx| {
                                                on_menu_open_change(1, *open, window, cx)
                                            }
                                        }),
                                )
                                .child(toolbar_icon_button(
                                    "reader-fullscreen-toggle",
                                    IconName::Maximize,
                                    "Toggle fullscreen (F or F11)",
                                    radius,
                                    move |_, window, _| window.toggle_fullscreen(),
                                )),
                        ),
                ),
        )
}

/// Floating lateral chevrons for navigating previous and next pages.
pub fn lateral_turners(
    _colors: UiColors,
    radius: Pixels,
    is_rtl: bool,
    vim_mode: bool,
    on_left: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_right: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> (Stateful<Div>, Stateful<Div>) {
    let (left_tooltip, right_tooltip) = page_turn_tooltips(is_rtl, vim_mode);

    let turner_radius = button_radius(radius, px(40.));
    let left_btn = Button::new("reader-prev-chevron")
        .icon(Icon::new(IconName::ChevronLeft).size(ICON_SIZE_LARGE))
        .with_size(ComponentSize::Size(px(40.)))
        .rounded(ButtonRounded::Size(turner_radius))
        .secondary()
        .outline()
        .tooltip(left_tooltip)
        .accessibility_label(left_tooltip)
        .on_click(move |event, window, cx| {
            on_left(event, window, cx);
        });

    let right_btn = Button::new("reader-next-chevron")
        .icon(Icon::new(IconName::ChevronRight).size(ICON_SIZE_LARGE))
        .with_size(ComponentSize::Size(px(40.)))
        .rounded(ButtonRounded::Size(turner_radius))
        .secondary()
        .outline()
        .tooltip(right_tooltip)
        .accessibility_label(right_tooltip)
        .on_click(move |event, window, cx| {
            on_right(event, window, cx);
        });

    let left_chevron = div()
        .id("reader-prev-hover-area")
        .group("reader-prev")
        .absolute()
        .left_0()
        .top(relative(0.35))
        .bottom(relative(0.35))
        .w(px(72.))
        .flex()
        .items_center()
        .pl_4()
        .child(
            div()
                .group_hover("reader-prev", |s| s.opacity(1.0))
                .opacity(0.0)
                .child(left_btn),
        );

    let right_chevron = div()
        .id("reader-next-hover-area")
        .group("reader-next")
        .absolute()
        .right_0()
        .top(relative(0.35))
        .bottom(relative(0.35))
        .w(px(72.))
        .flex()
        .items_center()
        .justify_end()
        .pr_4()
        .child(
            div()
                .group_hover("reader-next", |s| s.opacity(1.0))
                .opacity(0.0)
                .child(right_btn),
        );

    (left_chevron, right_chevron)
}

/// Configuration properties for reader presentation.
pub struct ReaderProps<'a> {
    pub reader: &'a Reader,
    pub colors: UiColors,
    pub radius: Pixels,
    pub book_title: SharedString,
    pub hud: Option<SharedString>,
    pub scroll_handle: Option<&'a ReaderScrollHandle>,
    pub header_menu_open: bool,
    pub vim_mode: bool,
}

/// Renders the complete reader view: pages canvas, progress indicator, HUD pills,
/// lateral turn chevrons, autohiding header, shortcuts help overlay, and continuous scrollbar.
#[allow(clippy::too_many_arguments)]
pub fn render_reader(
    props: ReaderProps<'_>,
    on_back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_set_fit: impl Fn(FitMode, &mut Window, &mut App) + 'static,
    on_set_layout: impl Fn(PageLayout, &mut Window, &mut App) + 'static,
    on_set_direction: impl Fn(ReadingDirection, &mut Window, &mut App) + 'static,
    on_toggle_cover: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_set_spread_override: impl Fn(PageSpreadOverride, &mut Window, &mut App) + 'static,
    on_turn_prev: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_turn_next: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_menu_open_change: impl Fn(u8, bool, &mut Window, &mut App) + 'static,
    on_mouse_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_mouse_move: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    on_mouse_up: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    on_scroll: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
    on_pinch: impl Fn(&PinchEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let reader = props.reader;
    let vp = reader.viewport;

    // Pages are drawn at a size and position we compute ourselves, so what you see is exactly
    // what the fit mode and zoom say, independent of the texture's pixel size. During a page
    // turn the outgoing and incoming pages are both drawn, shifted along the same strip.
    let mut content: Vec<AnyElement> = Vec::new();
    if let Some(error) = &reader.error {
        content.push(reader_error(
            format!("Couldn't open this book: {error}"),
            props.colors,
        ));
    } else if reader.continuous {
        match continuous_canvas_state(reader) {
            ContinuousCanvasState::Loading => {
                content.push(reader_loading(props.colors));
            }
            ContinuousCanvasState::Empty => {
                content.push(reader_error("No pages found in archive", props.colors));
            }
            ContinuousCanvasState::Pages => {
                let width = vp.width * reader.zoom;
                let left = (vp.width - width) / 2.0 - reader.off.0;
                let visible_top = reader.off.1;
                let visible_bottom = visible_top + vp.height;
                let (first, last) =
                    reader.continuous_visible_range(visible_top, visible_bottom, &vp);
                let cache = reader.ensure_continuous_cache(&vp);
                if reader.total > 0 && !cache.tops.is_empty() {
                    for ix in first..=last {
                        let top = cache.tops[ix];
                        let height = cache.heights[ix];
                        let overlap = if reader.webcomics && ix + 1 < reader.total {
                            1.0
                        } else {
                            0.0
                        };
                        if let Some(page) = reader.images.get(&ix) {
                            content.push(page_layer(
                                &page.image,
                                left,
                                top - reader.off.1,
                                (width, height + overlap),
                            ));
                        } else if let Some(error) = reader.failed.get(&ix) {
                            content.push(reader_page_error(
                                format!("Couldn't decode page {}: {error}", ix + 1),
                                left,
                                top - reader.off.1,
                                width,
                                height + overlap,
                                props.colors,
                            ));
                        } else {
                            content.push(
                                div()
                                    .absolute()
                                    .left(px(left))
                                    .top(px(top - reader.off.1))
                                    .w(px(width))
                                    .h(px(height + overlap))
                                    .bg(with_alpha(props.colors.surface, 0.35))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Spinner::new().small().color(props.colors.muted))
                                    .into_any_element(),
                            );
                        }
                    }
                }
            }
        }
    } else {
        let drag_x = if reader.transition.is_none() {
            reader.swipe.offset_x()
        } else {
            0.0
        };
        let (shift_out, shift_in) = match &reader.transition {
            Some(transition) => (
                transition.outgoing_shift() * vp.width,
                transition.incoming_shift() * vp.width,
            ),
            None => (0.0, drag_x),
        };
        if drag_x.abs() > 0.01 && vp.width >= 1.0 {
            let swiping_left = drag_x < 0.0;
            let forward = if reader.reading_direction.is_rtl() {
                !swiping_left
            } else {
                swiping_left
            };
            if let Some(neighbor_primary) = reader.neighbor_page(forward) {
                let neighbor_shift = if swiping_left {
                    drag_x + vp.width
                } else {
                    drag_x - vp.width
                };
                let arrive = if forward {
                    yomu::layout::Arrive::Start
                } else {
                    yomu::layout::Arrive::End
                };
                if reader.is_double_page_active() {
                    let s_idx = reader.spread_index_for_page(neighbor_primary);
                    if let Some(spread) = reader.pages_for_spread(s_idx) {
                        let vis = layout::visual_spread(spread, reader.reading_direction);
                        if let (Some(l_idx), Some(r_idx)) = (vis.left_page, vis.right_page) {
                            if let (Some(left), Some(right)) =
                                (reader.images.get(&l_idx), reader.images.get(&r_idx))
                            {
                                let (left_display, right_display) = layout::spread_display_sizes(
                                    reader.fit,
                                    reader.zoom,
                                    Reader::orig_of(left),
                                    Reader::orig_of(right),
                                    layout::SPREAD_GAP,
                                    &vp,
                                );
                                let max = layout::spread_max_offset(
                                    left_display,
                                    right_display,
                                    layout::SPREAD_GAP,
                                    &vp,
                                );
                                let off = layout::arrival_offset(arrive, max);
                                let (left_pos, right_pos) = layout::spread_origins(
                                    off,
                                    left_display,
                                    right_display,
                                    layout::SPREAD_GAP,
                                    &vp,
                                );
                                content.push(page_layer(
                                    &left.image,
                                    left_pos.0 + neighbor_shift,
                                    left_pos.1,
                                    left_display,
                                ));
                                content.push(page_layer(
                                    &right.image,
                                    right_pos.0 + neighbor_shift,
                                    right_pos.1,
                                    right_display,
                                ));
                            }
                        } else {
                            let single_idx =
                                vis.left_page.or(vis.right_page).unwrap_or(neighbor_primary);
                            if let Some(page) = reader.images.get(&single_idx) {
                                let display = layout::display_size(
                                    reader.fit,
                                    reader.zoom,
                                    Reader::orig_of(page),
                                    &vp,
                                );
                                let max = layout::max_offset(display, &vp);
                                let off = layout::arrival_offset(arrive, max);
                                let (left, top) = layout::origin(off, display, &vp);
                                content.push(page_layer(
                                    &page.image,
                                    left + neighbor_shift,
                                    top,
                                    display,
                                ));
                            }
                        }
                    }
                } else if let Some(page) = reader.images.get(&neighbor_primary) {
                    let display =
                        layout::display_size(reader.fit, reader.zoom, Reader::orig_of(page), &vp);
                    let max = layout::max_offset(display, &vp);
                    let off = layout::arrival_offset(arrive, max);
                    let (left, top) = layout::origin(off, display, &vp);
                    content.push(page_layer(&page.image, left + neighbor_shift, top, display));
                }
            }
        }
        if let Some(outgoing) = &reader.outgoing {
            content.push(page_layer(
                &outgoing.image,
                outgoing.origin.0 + shift_out,
                outgoing.origin.1,
                outgoing.display,
            ));
            if let Some(second) = &outgoing.second {
                content.push(page_layer(
                    &second.image,
                    second.origin.0 + shift_out,
                    second.origin.1,
                    second.display,
                ));
            }
        }
        if reader.is_double_page_active() {
            let vis = reader.active_visual_spread();
            if let (Some(left_idx), Some(right_idx)) = (vis.left_page, vis.right_page) {
                let left_page = reader.images.get(&left_idx);
                let right_page = reader.images.get(&right_idx);
                if let (Some(left), Some(right)) = (left_page, right_page) {
                    let (left_display, right_display) = layout::spread_display_sizes(
                        reader.fit,
                        reader.zoom,
                        Reader::orig_of(left),
                        Reader::orig_of(right),
                        layout::SPREAD_GAP,
                        &vp,
                    );
                    let (left_pos, right_pos) = layout::spread_origins(
                        reader.off,
                        left_display,
                        right_display,
                        layout::SPREAD_GAP,
                        &vp,
                    );
                    content.push(page_layer(
                        &left.image,
                        left_pos.0 + shift_in,
                        left_pos.1,
                        left_display,
                    ));
                    content.push(page_layer(
                        &right.image,
                        right_pos.0 + shift_in,
                        right_pos.1,
                        right_display,
                    ));
                } else if reader.outgoing.is_none() {
                    let failed_left = reader.failed.get(&left_idx);
                    let failed_right = reader.failed.get(&right_idx);
                    if let Some(err) = failed_left {
                        content.push(reader_error(
                            format!("Couldn't decode page {}: {err}", left_idx + 1),
                            props.colors,
                        ));
                    } else if let Some(err) = failed_right {
                        content.push(reader_error(
                            format!("Couldn't decode page {}: {err}", right_idx + 1),
                            props.colors,
                        ));
                    } else if reader.pages.is_none()
                        || (!reader.images.contains_key(&left_idx)
                            || !reader.images.contains_key(&right_idx))
                    {
                        content.push(reader_loading(props.colors));
                    }
                }
            } else {
                let single_idx = vis.left_page.or(vis.right_page).unwrap_or(reader.page);
                if let Some(page) = reader.images.get(&single_idx) {
                    let display =
                        layout::display_size(reader.fit, reader.zoom, Reader::orig_of(page), &vp);
                    let (left, top) = layout::origin(reader.off, display, &vp);
                    content.push(page_layer(&page.image, left + shift_in, top, display));
                } else if reader.outgoing.is_none() {
                    if let Some(error) = reader.failed.get(&single_idx) {
                        content.push(reader_error(
                            format!("Couldn't decode page {}: {error}", single_idx + 1),
                            props.colors,
                        ));
                    } else if reader.pages.is_none() || !reader.images.contains_key(&single_idx) {
                        content.push(reader_loading(props.colors));
                    }
                }
            }
        } else if let Some(page) = reader.current() {
            let display = layout::display_size(reader.fit, reader.zoom, Reader::orig_of(page), &vp);
            let (left, top) = layout::origin(reader.off, display, &vp);
            content.push(page_layer(&page.image, left + shift_in, top, display));
        } else if reader.total == 0 && reader.pages.is_some() {
            content.push(reader_error("No pages found in archive", props.colors));
        } else if reader.outgoing.is_none() {
            if let Some(error) = reader.failed.get(&reader.page) {
                content.push(reader_error(
                    format!("Couldn't decode page {}: {error}", reader.page + 1),
                    props.colors,
                ));
            } else if reader.pages.is_none() || !reader.images.contains_key(&reader.page) {
                content.push(reader_loading(props.colors));
            }
        }
    }

    let info = reader.show_info.then(|| {
        pill(
            div().absolute().bottom_4().left_0().right_0(),
            format!(
                "{}  ·  {}  ·  {}%  ·  {}",
                reader.current_page_str(),
                reader.fit.label(),
                (reader.zoom * 100.0).round() as i32,
                if reader.webcomics {
                    "Webcomics"
                } else if reader.continuous {
                    "Continuous"
                } else if reader.is_double_page_active() {
                    "Double Page"
                } else {
                    "Single Page"
                }
            ),
            props.colors,
            props.radius,
        )
    });
    let hud = props.hud.map(|text| {
        let p = pill(
            div().absolute().top_4().left_0().right_0(),
            text,
            props.colors,
            props.radius,
        );
        gpui_kit::base::animation::EffectTransition::new(std::time::Duration::from_millis(120))
            .ease(gpui_kit::base::animation::ease_out_cubic)
            .fade(0.0, 1.0)
            .apply(p, "reader-hud-fade")
    });

    let vim_status = reader.vim.status().map(|text| {
        let base = if reader.show_info {
            div().absolute().bottom(px(56.)).left_0().right_0()
        } else {
            div().absolute().bottom_4().left_0().right_0()
        };
        pill(base, text, props.colors, props.radius).into_any_element()
    });

    let is_rtl = reader.reading_direction.is_rtl();
    let on_turn_prev: ReaderClickCallback = Rc::new(on_turn_prev);
    let on_turn_next: ReaderClickCallback = Rc::new(on_turn_next);
    let (left_cb, right_cb) = if is_rtl {
        (on_turn_next.clone(), on_turn_prev.clone())
    } else {
        (on_turn_prev.clone(), on_turn_next.clone())
    };

    let current_page_str = reader.current_page_str();
    let top_bar = reader_header(
        props.book_title,
        current_page_str,
        reader.fit,
        reader.page_layout,
        reader.reading_direction,
        reader.first_page_is_cover,
        reader.current_spread_override(),
        props.header_menu_open,
        props.vim_mode,
        props.colors,
        props.radius,
        on_back,
        on_set_fit,
        on_set_layout,
        on_set_direction,
        on_toggle_cover,
        on_set_spread_override,
        {
            let l = left_cb.clone();
            move |e, w, cx| l(e, w, cx)
        },
        {
            let r = right_cb.clone();
            move |e, w, cx| r(e, w, cx)
        },
        on_menu_open_change,
    );

    let (left_chevron, right_chevron) = {
        let l = left_cb.clone();
        let r = right_cb.clone();
        lateral_turners(
            props.colors,
            props.radius,
            is_rtl,
            props.vim_mode,
            move |e, w, cx| l(e, w, cx),
            move |e, w, cx| r(e, w, cx),
        )
    };

    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .bg(props.colors.background)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            on_mouse_down(event, window, cx);
        })
        .on_mouse_move(move |event, window, cx| {
            on_mouse_move(event, window, cx);
        })
        .on_mouse_up(MouseButton::Left, move |event, window, cx| {
            on_mouse_up(event, window, cx);
        })
        .on_scroll(move |event, window, cx| {
            on_scroll(event, window, cx);
        })
        .capture_pinch(move |event, window, cx| {
            on_pinch(event, window, cx);
        })
        .children(content)
        .children(info)
        .children(hud)
        .children(vim_status)
        .child(top_bar)
        .when(!reader.continuous, |this| {
            this.child(left_chevron).child(right_chevron)
        })
        .when_some(props.scroll_handle, |this, handle| {
            this.vertical_scrollbar(handle)
        })
        .into_any_element()
}

pub use super::reader_state::Reader;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use yomu::archive::SourceKind;
    use yomu::library::{Book, Settings};

    #[test]
    fn continuous_canvas_state_distinguishes_loading_empty_and_pages() {
        let book = Book {
            id: "cont-test".into(),
            title: "Continuous Test".into(),
            series: None,
            path: PathBuf::from("/nonexistent/cont.cbz"),
            kind: SourceKind::Archive,
            page_count: 0,
            current_page: 0,
            opened: true,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        let settings = Settings {
            continuous: true,
            ..Default::default()
        };
        let mut reader = Reader::new(&book, &settings);
        assert_eq!(
            continuous_canvas_state(&reader),
            ContinuousCanvasState::Loading
        );

        reader.pages = Some(Arc::new(Vec::new()));
        reader.total = 0;
        assert_eq!(
            continuous_canvas_state(&reader),
            ContinuousCanvasState::Empty
        );

        reader.pages = Some(Arc::new(vec!["01.png".into()]));
        reader.total = 1;
        assert_eq!(
            continuous_canvas_state(&reader),
            ContinuousCanvasState::Pages
        );
    }

    #[test]
    fn page_turn_tooltips_respect_rtl_and_vim_mode() {
        assert_eq!(
            page_turn_tooltips(false, false),
            ("Previous page (Left)", "Next page (Right)")
        );
        assert_eq!(
            page_turn_tooltips(true, false),
            ("Next page (Left)", "Previous page (Right)")
        );
        assert_eq!(
            page_turn_tooltips(false, true),
            ("Previous page (Left or K)", "Next page (Right or J)")
        );
        assert_eq!(
            page_turn_tooltips(true, true),
            ("Next page (Left or J)", "Previous page (Right or K)")
        );
    }
}
