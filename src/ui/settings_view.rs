//! Split-pane Settings view matching macOS Human Interface Guidelines.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{
    Button, ButtonRounded, ButtonVariants, Toggle, ToggleGroup, ToggleVariants,
};
use gpui_kit::component::description_list::DescriptionList;
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::label::Label;
use gpui_kit::component::link::Link;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectState};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::sidebar::{Sidebar, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Icon, Side, Sizable, Size, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Div, ElementId, Entity, FontWeight, InteractiveElement,
    Pixels, ScrollHandle, SharedString, Styled, Window, div, img, px,
};

use super::components::{
    CONTROL_HEIGHT_TOOLBAR, ICON_SIZE_COMPACT, ICON_SIZE_STANDARD, button_radius, with_alpha,
};
use super::overlays::SettingsTab;
use super::theme::{UiColors, is_standalone_scheme};
use crate::library::{
    BorderSize, CornerRounding, PageLayout, ReadingDirection, Settings, ThemeModePreference,
    ThumbnailSize,
};

pub struct SettingsViewProps<'a> {
    pub scroll_handle: &'a ScrollHandle,
    pub spread_ratio_slider: &'a Entity<SliderState>,
    pub scheme_select: &'a Entity<SelectState<SearchableVec<SharedString>>>,
    pub current_tab: SettingsTab,
    pub settings: &'a Settings,
    pub cache_size_str: String,
    pub vim_mode: bool,
    pub colors: UiColors,
    pub radius: Pixels,
    pub logo: std::sync::Arc<gpui_kit::RenderImage>,
    pub compact: bool,
}

pub fn render_settings_view(
    props: SettingsViewProps,
    on_select_tab: impl Fn(SettingsTab, &mut Window, &mut App) + 'static,
    on_set_page_layout: impl Fn(PageLayout, &mut Window, &mut App) + 'static,
    on_set_reading_direction: impl Fn(ReadingDirection, &mut Window, &mut App) + 'static,
    on_toggle_first_page_is_cover: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_continuous: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_webcomics: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_group_series: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_remember_zoom: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_vim_mode: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_status_bar: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_set_theme_mode: impl Fn(ThemeModePreference, &mut Window, &mut App) + 'static,
    on_set_thumbnail_size: impl Fn(ThumbnailSize, &mut Window, &mut App) + 'static,
    on_set_corner_rounding: impl Fn(CornerRounding, &mut Window, &mut App) + 'static,
    on_set_border_size: impl Fn(BorderSize, &mut Window, &mut App) + 'static,
    on_clear_cache: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_reset_settings: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_reset_all_data: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_select_tab = std::rc::Rc::new(on_select_tab);
    let on_set_page_layout = std::rc::Rc::new(on_set_page_layout);
    let on_set_reading_direction = std::rc::Rc::new(on_set_reading_direction);
    let on_set_theme_mode = std::rc::Rc::new(on_set_theme_mode);
    let on_set_thumbnail_size = std::rc::Rc::new(on_set_thumbnail_size);
    let on_set_corner_rounding = std::rc::Rc::new(on_set_corner_rounding);
    let on_set_border_size = std::rc::Rc::new(on_set_border_size);
    let colors = props.colors;

    let tabs = [
        (SettingsTab::General, IconName::Settings),
        (SettingsTab::Appearance, IconName::Palette),
        (SettingsTab::Reader, IconName::BookOpen),
        (SettingsTab::Shortcuts, IconName::Keyboard),
        (SettingsTab::Advanced, IconName::Database),
        (SettingsTab::About, IconName::Info),
    ];

    let compact = props.compact;

    let navigation = if compact {
        let on_select_tab = on_select_tab.clone();
        div()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .pr_10()
                    .items_center()
                    .child(
                        Label::new("Preferences")
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.foreground),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px_2()
                    .debug_selector(|| "settings-compact-tabs".into())
                    .child(
                        TabBar::new("settings-compact-tabs")
                            .underline()
                            .menu(true)
                            .selected_index(props.current_tab.to_index())
                            .children(tabs.iter().map(|&(tab, _)| Tab::new().label(tab.label())))
                            .on_click(move |ix, window, cx| {
                                if let Some(&(tab, _)) = tabs.get(*ix) {
                                    on_select_tab(tab, window, cx);
                                }
                            }),
                    ),
            )
            .into_any_element()
    } else {
        div()
            .h_full()
            .debug_selector(|| "settings-sidebar".into())
            .child(
                Sidebar::new("settings-sidebar")
                    .rounded_l(props.radius)
                    .border_l_1()
                    .border_t_1()
                    .border_b_1()
                    .border_color(colors.border)
                    .side(Side::Left)
                    .w(px(200.))
                    .h_full()
                    .collapsible(false)
                    .collapsed(false)
                    .header(
                        h_flex().w_full().h(px(28.)).items_center().px_1().child(
                            Label::new("Preferences")
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.foreground),
                        ),
                    )
                    .child(SidebarMenu::new().children(tabs.iter().map(|&(tab, icon)| {
                        let on_select_tab = on_select_tab.clone();
                        let is_active = props.current_tab == tab;
                        SidebarMenuItem::new(tab.label())
                            .icon(Icon::new(icon).size(ICON_SIZE_STANDARD))
                            .active(is_active)
                            .on_click(move |_, window, cx| on_select_tab(tab, window, cx))
                    }))),
            )
            .into_any_element()
    };

    div()
        .size_full()
        .rounded(props.radius)
        .overflow_hidden()
        .flex()
        .when(compact, |d| d.flex_col())
        .when(!compact, |d| d.flex_row())
        .items_stretch()
        .bg(colors.background)
        // Adaptive Settings Navigation (Left Sidebar on wide, top TabBar on narrow)
        .child(navigation)
        // Settings Content Pane
        .child(
            div()
                .debug_selector(|| "settings-content-area".into())
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("settings-content-scroll")
                        .flex_1()
                        .w_full()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .track_scroll(props.scroll_handle)
                        .scroll_bounce(true)
                        .scroll_wheel(false)
                        .when(compact, |d| d.px_4().pt_3().pb_5())
                        .when(!compact, |d| d.pl_6().pr_10().pt_4().pb_6())
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child({
                            let tab_content = match props.current_tab {
                                SettingsTab::General => render_tab_general(
                                    props.settings,
                                    colors,
                                    props.radius,
                                    on_toggle_continuous,
                                    on_toggle_group_series,
                                    on_set_thumbnail_size,
                                    on_toggle_status_bar,
                                ),
                                SettingsTab::Appearance => render_tab_appearance(
                                    props.settings,
                                    props.scheme_select,
                                    colors,
                                    props.radius,
                                    on_set_theme_mode.clone(),
                                    on_set_corner_rounding,
                                    on_set_border_size,
                                ),
                                SettingsTab::Reader => render_tab_reader(
                                    props.settings,
                                    props.spread_ratio_slider,
                                    colors,
                                    props.radius,
                                    on_set_page_layout,
                                    on_set_reading_direction,
                                    on_toggle_first_page_is_cover,
                                    on_toggle_continuous,
                                    on_toggle_webcomics,
                                    on_toggle_remember_zoom,
                                    on_toggle_vim_mode,
                                ),
                                SettingsTab::Shortcuts => render_tab_shortcuts(
                                    colors,
                                    props.radius,
                                    props.vim_mode,
                                    compact,
                                ),
                                SettingsTab::Advanced => render_tab_advanced(
                                    &props.cache_size_str,
                                    colors,
                                    props.radius,
                                    on_clear_cache,
                                    on_reset_settings,
                                    on_reset_all_data,
                                ),
                                SettingsTab::About => {
                                    render_tab_about(colors, props.radius, props.logo, compact)
                                }
                            };

                            div()
                                .w_full()
                                .min_w_0()
                                .debug_selector(|| "settings-scroll-child".into())
                                .child({
                                    let duration = std::time::Duration::from_millis(140);
                                    gpui_kit::base::animation::EffectTransition::new(duration)
                                        .ease(gpui_kit::base::animation::ease_out_cubic)
                                        .fade(0.85, 1.0)
                                        .apply(
                                            tab_content.w_full().min_w_0(),
                                            ("settings-tab-fade", props.current_tab.to_index()),
                                        )
                                })
                        }),
                ),
        )
        .into_any_element()
}

fn settings_card(colors: UiColors, radius: Pixels) -> GroupBox {
    GroupBox::new()
        .w_full()
        .min_w_0()
        .outline()
        .rounded(radius)
        .bg(with_alpha(colors.surface, 0.65))
        .border_color(colors.border)
}

fn settings_divider(colors: UiColors) -> Separator {
    Separator::horizontal().color(colors.border)
}

fn settings_row(
    title: &'static str,
    description: impl Into<SharedString>,
    colors: UiColors,
) -> Div {
    div()
        .w_full()
        .min_w_0()
        .min_h(px(40.))
        .px_4()
        .py_2p5()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    Label::new(title)
                        .w_full()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.foreground),
                )
                .child(
                    Label::new(description)
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted),
                ),
        )
}

pub fn macos_dropdown_button<T: Clone + PartialEq + 'static>(
    id: impl Into<ElementId>,
    label: &str,
    radius: Pixels,
    options: Vec<(String, T, bool)>,
    on_select: std::rc::Rc<dyn Fn(T, &mut Window, &mut App)>,
) -> AnyElement {
    let btn_r = button_radius(radius, CONTROL_HEIGHT_TOOLBAR);
    Button::new(id)
        .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
        .outline()
        .dropdown_caret(true)
        .rounded(ButtonRounded::Size(btn_r))
        .label(label.to_string())
        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
            menu = menu
                .check_side(Side::Left)
                .min_w(px(160.))
                .max_h(px(280.))
                .scrollable(true);
            for (opt_label, val, checked) in &options {
                let on_select = on_select.clone();
                let val = val.clone();
                menu = menu.item(
                    PopupMenuItem::new(opt_label.clone())
                        .checked(*checked)
                        .on_click(move |_, window, cx| on_select(val.clone(), window, cx)),
                );
            }
            menu
        })
        .into_any_element()
}

fn render_tab_general(
    settings: &Settings,
    colors: UiColors,
    radius: Pixels,
    on_toggle_continuous: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_group_series: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_set_thumbnail_size: std::rc::Rc<dyn Fn(ThumbnailSize, &mut Window, &mut App)>,
    on_toggle_status_bar: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
        settings_card(colors, radius)
            .child(
                settings_row(
                    "Default Reading Layout",
                    "Toggle between single-page book turns and continuous vertical strip.",
                    colors,
                )
                .child(
                    Switch::new("gen-continuous-mode-switch")
                        .accessibility_label("Continuous vertical reading mode")
                        .small()
                        .checked(settings.continuous)
                        .on_change(move |val, window, cx| on_toggle_continuous(*val, window, cx)),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Status Bar",
                    "Show contextual view and selection information at the bottom of the main pane.",
                    colors,
                )
                .child(
                    div()
                        .debug_selector(|| "status-bar-switch".into())
                        .child(
                            Switch::new("status-bar-switch-control")
                                .accessibility_label("Show status bar")
                                .small()
                                .checked(settings.show_status_bar)
                                .on_change(move |val, window, cx| {
                                    on_toggle_status_bar(*val, window, cx)
                                }),
                        ),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Folder & Series Grouping",
                    "Group volumes sharing a common directory or series name into single cards.",
                    colors,
                )
                .child(
                    Switch::new("group-series-switch")
                        .accessibility_label("Folder grouping")
                        .small()
                        .checked(settings.group_series)
                        .on_change(move |val, window, cx| on_toggle_group_series(*val, window, cx)),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Thumbnail Size",
                    "Size of book covers in the library grid view.",
                    colors,
                )
                .child(macos_dropdown_button(
                    "cycle-thumb-btn-lib",
                    settings.thumbnail_size.label(),
                    radius,
                    ThumbnailSize::ALL
                        .into_iter()
                        .map(|s| (s.label().to_string(), s, s == settings.thumbnail_size))
                        .collect(),
                    on_set_thumbnail_size,
                )),
            ),
    )
}

fn render_tab_appearance(
    settings: &Settings,
    scheme_select: &Entity<SelectState<SearchableVec<SharedString>>>,
    colors: UiColors,
    radius: Pixels,
    on_set_theme_mode: std::rc::Rc<dyn Fn(ThemeModePreference, &mut Window, &mut App)>,
    on_set_corner_rounding: std::rc::Rc<dyn Fn(CornerRounding, &mut Window, &mut App)>,
    on_set_border_size: std::rc::Rc<dyn Fn(BorderSize, &mut Window, &mut App)>,
) -> Div {
    let is_custom_standalone = is_standalone_scheme(&settings.color_scheme);
    let standalone_note = if is_custom_standalone {
        Some(
            div()
                .px_4()
                .pb_2()
                .flex()
                .items_center()
                .gap_1p5()
                .child(
                    Icon::new(IconName::Info)
                        .size(ICON_SIZE_COMPACT)
                        .text_color(colors.muted),
                )
                .child(
                    Label::new(format!(
                        "“{}” uses its own desktop-managed standalone palette.",
                        settings.color_scheme
                    ))
                    .text_xs()
                    .text_color(colors.muted),
                ),
        )
    } else {
        None
    };

    let current_theme_mode = settings.theme_mode;

    div()
        .flex()
        .flex_col()
        .gap_4()
        // Consolidated Theme Section: Appearance Mode + Color Scheme
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Appearance Mode",
                        "Match desktop system theme or lock Light / Dark.",
                        colors,
                    )
                    .child(
                        ToggleGroup::new("theme-mode-toggle")
                            .segmented()
                            .single()
                            .outline()
                            .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                            .child(
                                Toggle::new("theme-mode-system")
                                    .label("System")
                                    .checked(current_theme_mode == ThemeModePreference::System),
                            )
                            .child(
                                Toggle::new("theme-mode-light")
                                    .label("Light")
                                    .checked(current_theme_mode == ThemeModePreference::Light),
                            )
                            .child(
                                Toggle::new("theme-mode-dark")
                                    .label("Dark")
                                    .checked(current_theme_mode == ThemeModePreference::Dark),
                            )
                            .on_click(move |checks, window, cx| {
                                let next = if checks.first().copied().unwrap_or(false) {
                                    ThemeModePreference::System
                                } else if checks.get(1).copied().unwrap_or(false) {
                                    ThemeModePreference::Light
                                } else if checks.get(2).copied().unwrap_or(false) {
                                    ThemeModePreference::Dark
                                } else {
                                    return;
                                };
                                if next != current_theme_mode {
                                    on_set_theme_mode(next, window, cx);
                                }
                            }),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Color Scheme",
                        "Switch between Catppuccin, Gruvbox, and custom desktop themes.",
                        colors,
                    )
                    .child(
                        Select::new(scheme_select)
                            .small()
                            .h(CONTROL_HEIGHT_TOOLBAR)
                            .w(px(180.)),
                    ),
                )
                .children(standalone_note),
        )
        // Section: Display Geometry
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Corner Rounding",
                        "Border curvature across cards, covers, and dialogs.",
                        colors,
                    )
                    .child(macos_dropdown_button(
                        "rounding-dropdown",
                        settings.corner_rounding.label(),
                        radius,
                        [
                            CornerRounding::None,
                            CornerRounding::Standard,
                            CornerRounding::Rounded,
                        ]
                        .into_iter()
                        .map(|r| (r.label().to_string(), r, r == settings.corner_rounding))
                        .collect(),
                        on_set_corner_rounding,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Card Border Thickness",
                        "Border outline width on cards and dialog panels.",
                        colors,
                    )
                    .child(macos_dropdown_button(
                        "border-dropdown",
                        settings.border_size.label(),
                        radius,
                        [BorderSize::None, BorderSize::Thin, BorderSize::Thick]
                            .into_iter()
                            .map(|b| (b.label().to_string(), b, b == settings.border_size))
                            .collect(),
                        on_set_border_size,
                    )),
                ),
        )
}

fn render_tab_reader(
    settings: &Settings,
    spread_ratio_slider: &Entity<SliderState>,
    colors: UiColors,
    radius: Pixels,
    on_set_page_layout: std::rc::Rc<dyn Fn(PageLayout, &mut Window, &mut App)>,
    on_set_reading_direction: std::rc::Rc<dyn Fn(ReadingDirection, &mut Window, &mut App)>,
    on_toggle_first_page_is_cover: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_continuous: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_webcomics: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_remember_zoom: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_vim_mode: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Div {
    let current_layout = settings.page_layout;
    let current_direction = settings.reading_direction;
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
        settings_card(colors, radius)
            .child(
                settings_row(
                    "Reading Layout",
                    "Choose between single-page display and dual-page side-by-side spreads.",
                    colors,
                )
                .child(
                    ToggleGroup::new("layout-toggle-settings")
                        .segmented()
                        .single()
                        .outline()
                        .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                        .child(
                            Toggle::new("layout-single")
                                .label("Single")
                                .checked(current_layout == PageLayout::Single),
                        )
                        .child(
                            Toggle::new("layout-double")
                                .label("Double")
                                .checked(current_layout == PageLayout::Double),
                        )
                        .on_click(move |checks, window, cx| {
                            let next = if checks.first().copied().unwrap_or(false) {
                                PageLayout::Single
                            } else if checks.get(1).copied().unwrap_or(false) {
                                PageLayout::Double
                            } else {
                                return;
                            };
                            if next != current_layout {
                                on_set_page_layout(next, window, cx);
                            }
                        }),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Reading Direction",
                    "Right-to-left for standard manga; left-to-right for western comics.",
                    colors,
                )
                .child(
                    ToggleGroup::new("direction-toggle-settings")
                        .segmented()
                        .single()
                        .outline()
                        .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                        .child(
                            Toggle::new("direction-rtl")
                                .label("RTL")
                                .checked(current_direction == ReadingDirection::RightToLeft),
                        )
                        .child(
                            Toggle::new("direction-ltr")
                                .label("LTR")
                                .checked(current_direction == ReadingDirection::LeftToRight),
                        )
                        .on_click(move |checks, window, cx| {
                            let next = if checks.first().copied().unwrap_or(false) {
                                ReadingDirection::RightToLeft
                            } else if checks.get(1).copied().unwrap_or(false) {
                                ReadingDirection::LeftToRight
                            } else {
                                return;
                            };
                            if next != current_direction {
                                on_set_reading_direction(next, window, cx);
                            }
                        }),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "First Page as Cover",
                    "Display the first page as an isolated single cover spread before pairing begins.",
                    colors,
                )
                .child(
                    Switch::new("first-page-cover-switch")
                        .accessibility_label("First page as cover")
                        .small()
                        .checked(settings.first_page_is_cover)
                        .on_change(move |val, window, cx| {
                            on_toggle_first_page_is_cover(*val, window, cx)
                        }),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Spread Detection Ratio",
                    "Aspect ratio threshold (W/H) to automatically detect single-image spreads.",
                    colors,
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Slider::new(spread_ratio_slider)
                                .accessibility_label("Spread detection ratio")
                                .w(px(140.)),
                        )
                        .child(
                            Label::new(format!("{:.2}", settings.spread_ratio_threshold))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.muted)
                                .w(px(34.)),
                        ),
                ),
            ),
    )
    .child(
        settings_card(colors, radius)
            .child(
                settings_row(
                    "Continuous Vertical Reading",
                    "Scroll through manga volumes vertically instead of single page turns.",
                    colors,
                )
                .child(
                    Switch::new("continuous-mode-switch")
                        .accessibility_label("Continuous vertical reading mode")
                        .small()
                        .checked(settings.continuous)
                        .on_change(move |val, window, cx| {
                            on_toggle_continuous(*val, window, cx)
                        }),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Webcomics Mode",
                    "Force continuous strip with zero gap between consecutive panels.",
                    colors,
                )
                .child(
                    Switch::new("webcomics-mode-switch")
                        .accessibility_label("Webcomics zero-gap mode")
                        .small()
                        .checked(settings.webcomics)
                        .on_change(move |val, window, cx| on_toggle_webcomics(*val, window, cx)),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Remember Zoom Across Books",
                    "Retain reader zoom magnification across comic books and sessions.",
                    colors,
                )
                .child(
                    Switch::new("remember-zoom-switch")
                        .accessibility_label("Remember per-book zoom")
                        .small()
                        .checked(settings.remember_zoom)
                        .on_change(move |val, window, cx| {
                            on_toggle_remember_zoom(*val, window, cx)
                        }),
                ),
            )
            .child(settings_divider(colors))
            .child(
                settings_row(
                    "Vim Keyboard Navigation",
                    "Enable Vim modal motions (j/k, gg, G, :) in reader and library.",
                    colors,
                )
                .child(
                    Switch::new("vim-mode-switch")
                        .accessibility_label("Vim keyboard navigation")
                        .small()
                        .checked(settings.vim_mode)
                        .on_change(move |val, window, cx| on_toggle_vim_mode(*val, window, cx)),
                ),
            ),
    )
}

fn shortcut_chips(shortcut: &str) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_1()
        .children(
            shortcut
                .split(" or ")
                .map(|part| Kbd::label(part.to_string())),
        )
}

fn render_tab_shortcuts(colors: UiColors, radius: Pixels, vim_mode: bool, compact: bool) -> Div {
    let shortcuts = super::overlays::app_shortcuts(vim_mode);

    if compact {
        let mut card = settings_card(colors, radius);
        for (ix, (action, shortcut)) in shortcuts.into_iter().enumerate() {
            if ix > 0 {
                card = card.child(settings_divider(colors));
            }
            card = card.child(
                div()
                    .w_full()
                    .min_w_0()
                    .px_4()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        Label::new(action)
                            .w_full()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.foreground),
                    )
                    .child(shortcut_chips(&shortcut)),
            );
        }
        return div().w_full().min_w_0().child(card);
    }

    div().w_full().min_w_0().child(
        settings_card(colors, radius).child(
            Table::new()
                .child(
                    TableHeader::new().child(
                        TableRow::new()
                            .child(TableHead::new().child("ACTION"))
                            .child(TableHead::new().child("KEYBOARD SHORTCUT")),
                    ),
                )
                .child(TableBody::new().children(shortcuts.into_iter().map(
                    |(action, shortcut)| {
                        TableRow::new()
                            .child(
                                TableCell::new()
                                    .child(action)
                                    .text_xs()
                                    .font_weight(FontWeight::NORMAL),
                            )
                            .child(TableCell::new().child(shortcut_chips(&shortcut)))
                    },
                ))),
        ),
    )
}

fn render_tab_advanced(
    cache_size: &str,
    colors: UiColors,
    radius: Pixels,
    on_clear_cache: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_reset_settings: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_reset_all_data: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let small_btn_r = button_radius(radius, px(24.));
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            settings_card(colors, radius).child(
                settings_row(
                    "Cover Image Cache",
                    format!("Currently using {cache_size} of local disk storage."),
                    colors,
                )
                .child(
                    Button::new("clear-cache-btn")
                        .secondary()
                        .outline()
                        .label("Clear Cache")
                        .rounded(ButtonRounded::Size(small_btn_r))
                        .small()
                        .on_click(on_clear_cache),
                ),
            ),
        )
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Reset Application Settings",
                        "Restores all appearance, theme, and reading preferences to factory defaults.",
                        colors,
                    )
                    .child(
                        Button::new("reset-settings-btn")
                            .secondary()
                            .outline()
                            .label("Reset Settings")
                            .rounded(ButtonRounded::Size(small_btn_r))
                            .small()
                            .on_click(on_reset_settings),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Reset All Library Data",
                        "Removes all imported books, marks, and reading progress. Comic files on disk are never touched.",
                        colors,
                    )
                    .child(
                        Button::new("reset-all-data-btn")
                            .danger()
                            .outline()
                            .label("Reset All Data")
                            .rounded(ButtonRounded::Size(small_btn_r))
                            .small()
                            .on_click(on_reset_all_data),
                    ),
                ),
        )
}

fn about_action_row(label: &'static str, action: impl IntoElement, colors: UiColors) -> Div {
    div()
        .w_full()
        .min_w_0()
        .min_h(px(32.))
        .px_4()
        .py_1()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            Label::new(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted),
        )
        .child(action)
}

fn render_tab_about(
    colors: UiColors,
    radius: Pixels,
    logo: std::sync::Arc<gpui_kit::RenderImage>,
    compact: bool,
) -> Div {
    let info_card = settings_card(colors, radius).child(
        DescriptionList::new()
            .columns(if compact { 1 } else { 2 })
            .bordered(false)
            .item("Programming Language", "Rust", 1)
            .item("UI Framework", "GPUI", 1)
            .item("Component Toolkit", "GPUI Kit", 1)
            .item("Application Type", "Native Desktop Application", 1),
    );

    div()
        .flex()
        .flex_col()
        .gap_3()
        // 1. Application Identity
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    div().size(px(48.)).rounded(radius).overflow_hidden().child(
                        img(logo)
                            .size_full()
                            .object_fit(gpui_kit::ObjectFit::Contain),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Label::new("Yomu")
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors.foreground),
                        )
                        .child(Tag::secondary().child(format!("v{}", env!("CARGO_PKG_VERSION")))),
                )
                .child(
                    Label::new("Manga & Comic Reader")
                        .text_xs()
                        .text_color(colors.muted),
                ),
        )
        // 2. Subtle Divider
        .child(settings_divider(colors))
        // 3, 4 & 5. Compact Technology Information, Developer Links & License
        .child(
            info_card
                .child(settings_divider(colors))
                .child(about_action_row(
                    "Developer",
                    Link::new("about-author-link-btn")
                        .href("https://github.com/sabisho")
                        .text_xs()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(Icon::new(IconName::Github).size(ICON_SIZE_COMPACT))
                                .child("sabisho"),
                        ),
                    colors,
                ))
                .child(settings_divider(colors))
                .child(about_action_row(
                    "Repository",
                    Link::new("about-repo-link-btn")
                        .href("https://github.com/sabisho/yomu")
                        .text_xs()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(Icon::new(IconName::ExternalLink).size(ICON_SIZE_COMPACT))
                                .child("sabisho/yomu"),
                        ),
                    colors,
                ))
                .child(settings_divider(colors))
                .child(about_action_row(
                    "License",
                    Tag::secondary().child("MIT License"),
                    colors,
                )),
        )
}
