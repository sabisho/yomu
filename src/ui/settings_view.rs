//! Split-pane Settings view matching macOS Human Interface Guidelines.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{
    Button, ButtonRounded, ButtonVariants, Toggle, ToggleGroup, ToggleVariants,
};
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
use std::rc::Rc;

use yomu::layout::FitMode;
use yomu::library::{
    BorderSize, CollectionSort, CornerRounding, PageLayout, ReadingDirection, Settings, SortBy,
    SortDirection, ThemeModePreference, ThumbnailSize,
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
    pub sidebar_width: Pixels,
    pub book_count: usize,
    pub data_dir: String,
}

pub struct SettingsCallbacks {
    pub on_select_tab: Rc<dyn Fn(SettingsTab, &mut Window, &mut App)>,
    pub on_toggle_status_bar: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_install_desktop: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    pub on_set_view_mode_grid: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_group_series: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_set_thumbnail_size: Rc<dyn Fn(ThumbnailSize, &mut Window, &mut App)>,
    pub on_set_sort: Rc<dyn Fn(SortBy, SortDirection, &mut Window, &mut App)>,
    pub on_set_collection_sort: Rc<dyn Fn(CollectionSort, &mut Window, &mut App)>,
    pub on_set_theme_mode: Rc<dyn Fn(ThemeModePreference, &mut Window, &mut App)>,
    pub on_reload_themes: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    pub on_set_corner_rounding: Rc<dyn Fn(CornerRounding, &mut Window, &mut App)>,
    pub on_set_border_size: Rc<dyn Fn(BorderSize, &mut Window, &mut App)>,
    pub on_set_fit_mode: Rc<dyn Fn(FitMode, &mut Window, &mut App)>,
    pub on_set_page_layout: Rc<dyn Fn(PageLayout, &mut Window, &mut App)>,
    pub on_set_reading_direction: Rc<dyn Fn(ReadingDirection, &mut Window, &mut App)>,
    pub on_toggle_first_page_is_cover: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_continuous: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_webcomics: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_remember_zoom: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_toggle_vim_mode: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    pub on_clear_cache: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    pub on_reset_settings: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    pub on_reset_all_data: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
}

pub fn render_settings_view(props: SettingsViewProps, cb: SettingsCallbacks) -> AnyElement {
    let colors = props.colors;

    let tabs = [
        (SettingsTab::General, IconName::Settings),
        (SettingsTab::Library, IconName::LayoutGrid),
        (SettingsTab::Appearance, IconName::Palette),
        (SettingsTab::Reader, IconName::BookOpen),
        (SettingsTab::Shortcuts, IconName::Keyboard),
        (SettingsTab::Advanced, IconName::Database),
        (SettingsTab::About, IconName::Info),
    ];

    let compact = props.compact;

    let navigation = if compact {
        let on_select_tab = cb.on_select_tab.clone();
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
                    .side(Side::Left)
                    .w(props.sidebar_width)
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
                        let on_select_tab = cb.on_select_tab.clone();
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
                                SettingsTab::General => {
                                    render_tab_general(props.settings, colors, props.radius, &cb)
                                }
                                SettingsTab::Library => {
                                    render_tab_library(props.settings, colors, props.radius, &cb)
                                }
                                SettingsTab::Appearance => render_tab_appearance(
                                    props.settings,
                                    props.scheme_select,
                                    colors,
                                    props.radius,
                                    &cb,
                                ),
                                SettingsTab::Reader => render_tab_reader(
                                    props.settings,
                                    props.spread_ratio_slider,
                                    colors,
                                    props.radius,
                                    &cb,
                                ),
                                SettingsTab::Shortcuts => render_tab_shortcuts(
                                    props.settings,
                                    colors,
                                    props.radius,
                                    props.vim_mode,
                                    compact,
                                    &cb,
                                ),
                                SettingsTab::Advanced => render_tab_advanced(
                                    &props.cache_size_str,
                                    colors,
                                    props.radius,
                                    &cb,
                                ),
                                SettingsTab::About => render_tab_about(
                                    colors,
                                    props.radius,
                                    props.logo,
                                    props.book_count,
                                    &props.data_dir,
                                ),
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
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w(px(120.))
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

fn segmented_toggle<T: Copy + PartialEq + 'static>(
    id: &'static str,
    current: T,
    options: Vec<(&'static str, &'static str, T)>,
    on_select: Rc<dyn Fn(T, &mut Window, &mut App)>,
) -> ToggleGroup {
    let values: Vec<T> = options.iter().map(|&(_, _, val)| val).collect();
    let mut group = ToggleGroup::new(id)
        .segmented()
        .single()
        .outline()
        .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR));
    for (opt_id, label, val) in options {
        group = group.child(Toggle::new(opt_id).label(label).checked(val == current));
    }
    group.on_click(move |checks, window, cx| {
        if let Some(ix) = checks.iter().position(|&c| c)
            && let Some(&next) = values.get(ix)
            && next != current
        {
            on_select(next, window, cx);
        }
    })
}

fn render_tab_general(
    settings: &Settings,
    colors: UiColors,
    radius: Pixels,
    cb: &SettingsCallbacks,
) -> Div {
    let on_toggle_status_bar = cb.on_toggle_status_bar.clone();
    let on_install_desktop = cb.on_install_desktop.clone();
    let small_btn_r = button_radius(radius, px(24.));

    let mut card = settings_card(colors, radius).child(
        settings_row(
            "Status Bar",
            "Show item counts and selection status at the bottom.",
            colors,
        )
        .child(
            div().debug_selector(|| "status-bar-switch".into()).child(
                Switch::new("status-bar-switch-control")
                    .accessibility_label("Show status bar")
                    .small()
                    .checked(settings.show_status_bar)
                    .on_change(move |val, window, cx| on_toggle_status_bar(*val, window, cx)),
            ),
        ),
    );

    if cfg!(target_os = "linux") {
        card = card.child(settings_divider(colors)).child(
            settings_row(
                "Desktop Integration",
                "Install application launcher entry and icon.",
                colors,
            )
            .child(
                Button::new("install-desktop-btn")
                    .secondary()
                    .outline()
                    .label("Install Entry")
                    .rounded(ButtonRounded::Size(small_btn_r))
                    .small()
                    .on_click(move |e, window, cx| on_install_desktop(e, window, cx)),
            ),
        );
    }

    div().flex().flex_col().gap_4().child(card)
}

fn render_tab_library(
    settings: &Settings,
    colors: UiColors,
    radius: Pixels,
    cb: &SettingsCallbacks,
) -> Div {
    let on_set_view_mode_grid = cb.on_set_view_mode_grid.clone();
    let on_toggle_group_series = cb.on_toggle_group_series.clone();
    let on_set_thumbnail_size = cb.on_set_thumbnail_size.clone();
    let on_set_sort = cb.on_set_sort.clone();
    let on_set_collection_sort = cb.on_set_collection_sort.clone();

    let current_sort_by = settings.sort_by;
    let current_sort_dir = settings.sort_direction;

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Default View Mode",
                        "Display the library as cover cards or compact rows.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "library-view-mode-toggle",
                        settings.view_mode_grid,
                        vec![
                            ("lib-view-grid", "Grid", true),
                            ("lib-view-list", "List", false),
                        ],
                        on_set_view_mode_grid,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Folder & Series Grouping",
                        "Group volumes from the same folder or series.",
                        colors,
                    )
                    .child(
                        Switch::new("group-series-switch")
                            .accessibility_label("Folder grouping")
                            .small()
                            .checked(settings.group_series)
                            .on_change(move |val, window, cx| {
                                on_toggle_group_series(*val, window, cx)
                            }),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row("Thumbnail Size", "Cover size in the library grid.", colors)
                        .child(segmented_toggle(
                            "cycle-thumb-btn-lib",
                            settings.thumbnail_size,
                            vec![
                                ("thumb-small", "Small", ThumbnailSize::Small),
                                ("thumb-medium", "Medium", ThumbnailSize::Medium),
                                ("thumb-large", "Large", ThumbnailSize::Large),
                            ],
                            on_set_thumbnail_size,
                        )),
                ),
        )
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Default Library Sort",
                        "Order used in All Manga and Downloads.",
                        colors,
                    )
                    .child(macos_dropdown_button(
                        "library-sort-by-dropdown",
                        current_sort_by.label(),
                        radius,
                        SortBy::ALL
                            .into_iter()
                            .map(|s| (s.label().to_string(), s, s == current_sort_by))
                            .collect(),
                        {
                            let on_set_sort = on_set_sort.clone();
                            Rc::new(move |by: SortBy, window, cx| {
                                on_set_sort(by, by.default_direction(), window, cx);
                            })
                        },
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Sort Direction",
                        "Ascending or descending order for library sorting.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "library-sort-dir-toggle",
                        current_sort_dir,
                        vec![
                            ("sort-dir-asc", "Ascending", SortDirection::Ascending),
                            ("sort-dir-desc", "Descending", SortDirection::Descending),
                        ],
                        Rc::new(move |dir, window, cx| {
                            on_set_sort(current_sort_by, dir, window, cx);
                        }),
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Collections Sort",
                        "Order of folders and series in the sidebar.",
                        colors,
                    )
                    .child(macos_dropdown_button(
                        "collections-sort-dropdown",
                        settings.collection_sort.label(),
                        radius,
                        CollectionSort::ALL
                            .into_iter()
                            .map(|s| (s.label().to_string(), s, s == settings.collection_sort))
                            .collect(),
                        on_set_collection_sort,
                    )),
                ),
        )
}

fn render_tab_appearance(
    settings: &Settings,
    scheme_select: &Entity<SelectState<SearchableVec<SharedString>>>,
    colors: UiColors,
    radius: Pixels,
    cb: &SettingsCallbacks,
) -> Div {
    let on_set_theme_mode = cb.on_set_theme_mode.clone();
    let on_reload_themes = cb.on_reload_themes.clone();
    let on_set_corner_rounding = cb.on_set_corner_rounding.clone();
    let on_set_border_size = cb.on_set_border_size.clone();
    let small_btn_r = button_radius(radius, px(24.));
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

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Appearance Mode",
                        "Follow system theme or lock Light or Dark.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "theme-mode-toggle",
                        settings.theme_mode,
                        vec![
                            ("theme-mode-system", "System", ThemeModePreference::System),
                            ("theme-mode-light", "Light", ThemeModePreference::Light),
                            ("theme-mode-dark", "Dark", ThemeModePreference::Dark),
                        ],
                        on_set_theme_mode,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Color Scheme",
                        "Palette for the interface and reader.",
                        colors,
                    )
                    .child(
                        div().w(px(168.)).flex_shrink_0().child(
                            Select::new(scheme_select)
                                .small()
                                .h(CONTROL_HEIGHT_TOOLBAR)
                                .w_full(),
                        ),
                    ),
                )
                .children(standalone_note)
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Custom Themes",
                        "Reload user theme files from disk.",
                        colors,
                    )
                    .child(
                        Button::new("reload-themes-btn")
                            .secondary()
                            .outline()
                            .label("Reload Themes")
                            .rounded(ButtonRounded::Size(small_btn_r))
                            .small()
                            .on_click(move |e, window, cx| on_reload_themes(e, window, cx)),
                    ),
                ),
        )
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Corner Rounding",
                        "Corner radius for cards, covers, and dialogs.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "rounding-toggle",
                        settings.corner_rounding,
                        vec![
                            ("rounding-none", "None", CornerRounding::None),
                            ("rounding-standard", "Standard", CornerRounding::Standard),
                            ("rounding-rounded", "Rounded", CornerRounding::Rounded),
                        ],
                        on_set_corner_rounding,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Card Border Thickness",
                        "Outline width for cards and panels.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "border-toggle",
                        settings.border_size,
                        vec![
                            ("border-none", "None", BorderSize::None),
                            ("border-thin", "Thin", BorderSize::Thin),
                            ("border-thick", "Thick", BorderSize::Thick),
                        ],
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
    cb: &SettingsCallbacks,
) -> Div {
    let on_set_fit_mode = cb.on_set_fit_mode.clone();
    let on_set_page_layout = cb.on_set_page_layout.clone();
    let on_set_reading_direction = cb.on_set_reading_direction.clone();
    let on_toggle_first_page_is_cover = cb.on_toggle_first_page_is_cover.clone();
    let on_toggle_continuous = cb.on_toggle_continuous.clone();
    let on_toggle_webcomics = cb.on_toggle_webcomics.clone();
    let on_toggle_remember_zoom = cb.on_toggle_remember_zoom.clone();

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Default Fit Mode",
                        "Initial page scaling when opening a book.",
                        colors,
                    )
                    .child(macos_dropdown_button(
                        "reader-fit-dropdown",
                        settings.fit.label(),
                        radius,
                        [
                            FitMode::Page,
                            FitMode::Width,
                            FitMode::Height,
                            FitMode::Original,
                        ]
                        .into_iter()
                        .map(|m| (m.label().to_string(), m, m == settings.fit))
                        .collect(),
                        on_set_fit_mode,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Reading Layout",
                        "Display one page or two-page spreads.",
                        colors,
                    )
                    .child(segmented_toggle(
                        "layout-toggle-settings",
                        settings.page_layout,
                        vec![
                            ("layout-single", "Single", PageLayout::Single),
                            ("layout-double", "Double", PageLayout::Double),
                        ],
                        on_set_page_layout,
                    )),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row("Reading Direction", "Page turn and spread order.", colors).child(
                        segmented_toggle(
                            "direction-toggle-settings",
                            settings.reading_direction,
                            vec![
                                ("direction-rtl", "RTL", ReadingDirection::RightToLeft),
                                ("direction-ltr", "LTR", ReadingDirection::LeftToRight),
                            ],
                            on_set_reading_direction,
                        ),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "First Page as Cover",
                        "Keep page 1 unpaired in double-page mode.",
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
                        "Minimum W/H ratio to treat an image as a spread.",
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
                        "Scroll vertically instead of turning pages.",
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
                        "Continuous vertical strip with no page gaps.",
                        colors,
                    )
                    .child(
                        Switch::new("webcomics-mode-switch")
                            .accessibility_label("Webcomics zero-gap mode")
                            .small()
                            .checked(settings.webcomics)
                            .on_change(move |val, window, cx| {
                                on_toggle_webcomics(*val, window, cx)
                            }),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Remember Zoom Across Books",
                        "Keep zoom level across books and sessions.",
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

fn render_tab_shortcuts(
    settings: &Settings,
    colors: UiColors,
    radius: Pixels,
    vim_mode: bool,
    compact: bool,
    cb: &SettingsCallbacks,
) -> Div {
    let on_toggle_vim_mode = cb.on_toggle_vim_mode.clone();
    let vim_card = settings_card(colors, radius).child(
        settings_row(
            "Vim Keyboard Navigation",
            "Use Vim motions (j/k, gg, G, :) to navigate.",
            colors,
        )
        .child(
            Switch::new("vim-mode-switch")
                .accessibility_label("Vim keyboard navigation")
                .small()
                .checked(settings.vim_mode)
                .on_change(move |val, window, cx| on_toggle_vim_mode(*val, window, cx)),
        ),
    );

    let shortcuts = super::overlays::app_shortcuts(vim_mode);

    let shortcuts_card = if compact {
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
        card
    } else {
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
        )
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_4()
        .child(vim_card)
        .child(shortcuts_card)
}

fn render_tab_advanced(
    cache_size: &str,
    colors: UiColors,
    radius: Pixels,
    cb: &SettingsCallbacks,
) -> Div {
    let on_clear_cache = cb.on_clear_cache.clone();
    let on_reset_settings = cb.on_reset_settings.clone();
    let on_reset_all_data = cb.on_reset_all_data.clone();
    let small_btn_r = button_radius(radius, px(24.));
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            settings_card(colors, radius).child(
                settings_row(
                    "Cover Image Cache",
                    format!("Using {cache_size} on disk."),
                    colors,
                )
                .child(
                    Button::new("clear-cache-btn")
                        .secondary()
                        .outline()
                        .label("Clear Cache")
                        .rounded(ButtonRounded::Size(small_btn_r))
                        .small()
                        .on_click(move |e, window, cx| on_clear_cache(e, window, cx)),
                ),
            ),
        )
        .child(
            settings_card(colors, radius)
                .child(
                    settings_row(
                        "Reset Application Settings",
                        "Restore preferences to their default values.",
                        colors,
                    )
                    .child(
                        Button::new("reset-settings-btn")
                            .secondary()
                            .outline()
                            .label("Reset Settings")
                            .rounded(ButtonRounded::Size(small_btn_r))
                            .small()
                            .on_click(move |e, window, cx| on_reset_settings(e, window, cx)),
                    ),
                )
                .child(settings_divider(colors))
                .child(
                    settings_row(
                        "Reset All Library Data",
                        "Clear library entries and progress. Source files are kept.",
                        colors,
                    )
                    .child(
                        Button::new("reset-all-data-btn")
                            .danger()
                            .outline()
                            .label("Reset All Data")
                            .rounded(ButtonRounded::Size(small_btn_r))
                            .small()
                            .on_click(move |e, window, cx| on_reset_all_data(e, window, cx)),
                    ),
                ),
        )
}

fn about_row(label: &'static str, value: impl IntoElement, colors: UiColors) -> Div {
    div()
        .w_full()
        .min_w_0()
        .min_h(px(30.))
        .px_4()
        .py_1()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            Label::new(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted),
        )
        .child(value)
}

fn about_value_label(text: impl Into<SharedString>, colors: UiColors) -> Label {
    Label::new(text)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.foreground)
}

fn platform_label() -> String {
    let os = match std::env::consts::OS {
        "linux" => {
            if cfg!(feature = "x11") {
                "Linux · X11"
            } else {
                "Linux · Wayland"
            }
        }
        "macos" => "macOS",
        "windows" => "Windows",
        other => other,
    };
    format!("{os} ({})", std::env::consts::ARCH)
}

fn render_tab_about(
    colors: UiColors,
    radius: Pixels,
    logo: std::sync::Arc<gpui_kit::RenderImage>,
    book_count: usize,
    data_dir: &str,
) -> Div {
    let library_summary = if book_count == 1 {
        "1 book".to_string()
    } else {
        format!("{book_count} books")
    };
    let details_card = settings_card(colors, radius)
        .child(about_row(
            "Supported Archives",
            about_value_label("CBZ, CBR, ZIP, RAR, Folders", colors),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Image Formats",
            about_value_label("JPEG, PNG, WebP, GIF", colors),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Library",
            about_value_label(library_summary, colors),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Data Directory",
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_end()
                .child(about_value_label(data_dir.to_string(), colors).truncate()),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Platform",
            about_value_label(platform_label(), colors),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "License",
            Tag::secondary().child(env!("CARGO_PKG_LICENSE")),
            colors,
        ));

    let project_card = settings_card(colors, radius)
        .child(about_row(
            "Developer",
            Link::new("about-author-link-btn")
                .href("https://github.com/sabisho")
                .text_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(Icon::new(IconName::Github).size(ICON_SIZE_COMPACT))
                        .child("sabisho"),
                ),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Source Code",
            Link::new("about-repo-link-btn")
                .href("https://github.com/sabisho/yomu")
                .text_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(Icon::new(IconName::ExternalLink).size(ICON_SIZE_COMPACT))
                        .child("github.com/sabisho/yomu"),
                ),
            colors,
        ))
        .child(settings_divider(colors))
        .child(about_row(
            "Report an Issue",
            Link::new("about-issues-link-btn")
                .href("https://github.com/sabisho/yomu/issues")
                .text_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(Icon::new(IconName::ExternalLink).size(ICON_SIZE_COMPACT))
                        .child("GitHub Issues"),
                ),
            colors,
        ));

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .w_full()
                .pt_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    div().size(px(44.)).rounded(radius).overflow_hidden().child(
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
                    Label::new("Minimal, GPU-accelerated manga & comic reader")
                        .text_xs()
                        .text_color(colors.muted),
                ),
        )
        .child(details_card)
        .child(project_card)
        .child(
            div().w_full().flex().justify_center().child(
                Label::new("Library removals never delete comic files from disk.")
                    .text_xs()
                    .text_color(colors.muted),
            ),
        )
}
