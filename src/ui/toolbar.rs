//! Main toolbar matching macOS Yomu design reference.

#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{
    Button, ButtonRounded, ButtonVariants, Toggle, ToggleGroup, ToggleVariants,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::toolbar::{Toolbar, ToolbarGroup};
use gpui_kit::component::{Icon, Side, Sizable, Size};
use gpui_kit::gpui::Anchor;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, FontWeight, InteractiveElement, Keystroke, MouseButton,
    Pixels, Styled, Window, div, px,
};

use super::components::{
    CONTROL_HEIGHT_TOOLBAR, ICON_SIZE_COMPACT, SPACE_SM, TOOLBAR_HEIGHT, button_radius,
    control_icon, toolbar_icon_button, with_alpha,
};
use super::theme::UiColors;
use yomu::library::{SortBy, SortDirection};

pub struct MainToolbarProps<'a> {
    pub can_go_back: bool,
    pub sidebar_collapsed: bool,
    pub is_scrolled: bool,
    pub show_search: bool,
    pub search_input: Option<&'a Entity<InputState>>,
    pub show_view_switches: bool,
    pub is_grid_mode: bool,
    pub show_grouping: bool,
    pub is_group_series: bool,
    pub show_sort: bool,
    pub sort_by: SortBy,
    pub sort_direction: SortDirection,
    pub is_client_decorated: bool,
    pub selection_count: usize,
    pub is_all_selected: bool,
    pub on_select_all: Option<std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    pub on_unselect_all: Option<std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    pub on_remove_selected: Option<std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    pub on_cancel_selection: Option<std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    pub colors: UiColors,
    pub radius: Pixels,
}

pub fn render_main_toolbar(
    props: MainToolbarProps,
    on_toggle_sidebar: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_toggle_grid: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_toggle_group_series: impl Fn(bool, &mut Window, &mut App) + 'static,
    on_change_sort: impl Fn(SortBy, SortDirection, &mut Window, &mut App) + 'static,
    on_close_window: Option<std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
) -> AnyElement {
    let on_toggle_grid = std::rc::Rc::new(on_toggle_grid);
    let on_toggle_group_series = std::rc::Rc::new(on_toggle_group_series);
    let on_change_sort = std::rc::Rc::new(on_change_sort);
    let colors = props.colors;
    let button_radius = button_radius(props.radius, CONTROL_HEIGHT_TOOLBAR);

    Toolbar::new("app-toolbar")
        .h(TOOLBAR_HEIGHT)
        .flex_shrink_0()
        .w_full()
        .px_4()
        .when(props.sidebar_collapsed && cfg!(target_os = "macos"), |s| {
            s.pl(px(80.))
        })
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(if props.is_scrolled {
            colors.border
        } else {
            colors.border.opacity(0.0)
        })
        // The three equal-width regions keep search centered in the main pane.
        .content(
            ToolbarGroup::new("toolbar-nav-group")
                .label("Navigation")
                .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(SPACE_SM)
                .child(
                    toolbar_icon_button(
                        "toolbar-sidebar-toggle",
                        IconName::PanelLeft,
                        "Toggle sidebar",
                        props.radius,
                        on_toggle_sidebar,
                    )
                    .debug_selector(|| "toolbar-sidebar-toggle".into()),
                )
                .when(props.can_go_back, |this| {
                    this.child(
                        toolbar_icon_button(
                            "group-back",
                            IconName::ChevronLeft,
                            "Back to library",
                            props.radius,
                            on_back,
                        )
                        .debug_selector(|| "group-back".into()),
                    )
                }),
        )
        // Center: Search input, responsive up to the preferred reading width.
        .content(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .when(props.show_search && props.selection_count == 0, |this| {
                    if let Some(input) = props.search_input {
                        let search_radius = super::components::button_radius(props.radius, px(30.));
                        this.child(
                            div()
                                .debug_selector(|| "main-search-input-box".into())
                                .w_full()
                                .max_w(px(560.))
                                .min_w_0()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    Input::new(input)
                                        .id("main-search-input")
                                        .small()
                                        .h(px(30.))
                                        .px_2p5()
                                        .gap_2()
                                        .rounded(search_radius)
                                        .bg(with_alpha(colors.surface, 0.72))
                                        .border_color(with_alpha(colors.border, 0.75))
                                        .cleanable(true)
                                        .bordered(true)
                                        .focus_bordered(true)
                                        .prefix(
                                            Icon::new(IconName::Search)
                                                .size(ICON_SIZE_COMPACT)
                                                .text_color(colors.muted),
                                        )
                                        .suffix(Kbd::new(
                                            Keystroke::parse(if cfg!(target_os = "macos") {
                                                "cmd-k"
                                            } else {
                                                "ctrl-k"
                                            })
                                            .expect("valid search shortcut keystroke"),
                                        ))
                                        .w_full(),
                                ),
                        )
                    } else {
                        this
                    }
                }),
        )
        // Right: Context-aware actions
        .content(
            ToolbarGroup::new("toolbar-actions-group")
                .label("Actions")
                .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                .when(props.selection_count == 0, |this| this.flex_1().min_w_0())
                .when(props.selection_count > 0, |this| this.flex_none())
                .items_center()
                .justify_end()
                .gap(SPACE_SM)
                .when(props.selection_count > 0, |this| {
                    let on_select_all = props.on_select_all.clone();
                    let on_unselect_all = props.on_unselect_all.clone();
                    let on_remove_selected = props.on_remove_selected.clone();
                    let on_cancel_selection = props.on_cancel_selection.clone();
                    let is_all_selected = props.is_all_selected;
                    this.content(
                        Label::new(format!("{} selected", props.selection_count))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.foreground),
                    )
                    .child(if is_all_selected {
                        toolbar_icon_button(
                            "unselect-all",
                            IconName::ListX,
                            "Clear selection",
                            props.radius,
                            move |e, window, cx| {
                                if let Some(f) = on_unselect_all.as_ref() {
                                    f(e, window, cx);
                                }
                            },
                        )
                        .debug_selector(|| "unselect-all".into())
                    } else {
                        toolbar_icon_button(
                            "select-all",
                            IconName::ListChecks,
                            "Select all in view",
                            props.radius,
                            move |e, window, cx| {
                                if let Some(f) = on_select_all.as_ref() {
                                    f(e, window, cx);
                                }
                            },
                        )
                        .debug_selector(|| "select-all".into())
                    })
                    // Keep `.danger()` via `.content(...)` so `ToolbarGroup::child`
                    // (`prepare_for_toolbar`) does not override it to `.ghost()`.
                    .content(
                        Button::new("select-remove")
                            .debug_selector(|| "select-remove".into())
                            .danger()
                            .size(CONTROL_HEIGHT_TOOLBAR)
                            .rounded(ButtonRounded::Size(button_radius))
                            .icon(control_icon(IconName::Trash))
                            .tooltip("Remove selected books from library")
                            .accessibility_label("Remove selected books from library")
                            .on_click(move |e, window, cx| {
                                if let Some(f) = on_remove_selected.as_ref() {
                                    f(e, window, cx);
                                }
                            }),
                    )
                    .child(
                        toolbar_icon_button(
                            "select-cancel",
                            IconName::X,
                            "Cancel selection (Esc)",
                            props.radius,
                            move |e, window, cx| {
                                if let Some(f) = on_cancel_selection.as_ref() {
                                    f(e, window, cx);
                                }
                            },
                        )
                        .debug_selector(|| "select-cancel".into()),
                    )
                })
                .when(props.selection_count == 0, |this| {
                    this
                        // 1. Grouping mode toggle
                        .when(props.show_grouping, |this| {
                            let on_toggle_group_series = on_toggle_group_series.clone();
                            let is_group_series = props.is_group_series;

                            this.content(
                                div()
                                    .debug_selector(|| "grouping-mode-toggle".into())
                                    .child(
                                        ToggleGroup::new("grouping-mode-toggle")
                                            .segmented()
                                            .single()
                                            .outline()
                                            .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                                            .child(
                                                Toggle::new("grouping-volumes")
                                                    .icon(control_icon(IconName::BookOpen))
                                                    .tooltip("Volumes view")
                                                    .checked(!is_group_series),
                                            )
                                            .child(
                                                Toggle::new("grouping-series")
                                                    .icon(control_icon(IconName::Folder))
                                                    .tooltip("Groups view")
                                                    .checked(is_group_series),
                                            )
                                            .on_click(move |checks, window, cx| {
                                                let next = if checks
                                                    .get(1)
                                                    .copied()
                                                    .unwrap_or(false)
                                                {
                                                    true
                                                } else if checks.first().copied().unwrap_or(false) {
                                                    false
                                                } else {
                                                    return;
                                                };
                                                if next != is_group_series {
                                                    on_toggle_group_series(next, window, cx);
                                                }
                                            }),
                                    ),
                            )
                        })
                        // 2. Contextual view toggle: switches between Grid and List view
                        .when(props.show_view_switches, |this| {
                            let on_toggle_grid = on_toggle_grid.clone();
                            let is_grid_mode = props.is_grid_mode;

                            this.content(
                                div().debug_selector(|| "view-mode-toggle".into()).child(
                                    ToggleGroup::new("view-mode-toggle")
                                        .segmented()
                                        .single()
                                        .outline()
                                        .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                                        .child(
                                            Toggle::new("view-mode-grid")
                                                .icon(control_icon(IconName::LayoutGrid))
                                                .tooltip("Grid view")
                                                .checked(is_grid_mode),
                                        )
                                        .child(
                                            Toggle::new("view-mode-list")
                                                .icon(control_icon(IconName::List))
                                                .tooltip("List view")
                                                .checked(!is_grid_mode),
                                        )
                                        .on_click(move |checks, window, cx| {
                                            let next = if checks.first().copied().unwrap_or(false) {
                                                true
                                            } else if checks.get(1).copied().unwrap_or(false) {
                                                false
                                            } else {
                                                return;
                                            };
                                            if next != is_grid_mode {
                                                on_toggle_grid(next, window, cx);
                                            }
                                        }),
                                ),
                            )
                        })
                        // 3. Sort Dropdown (neutral appearance when idle)
                        .when(props.show_sort, |this| {
                            let on_change_sort = on_change_sort.clone();
                            let current_by = props.sort_by;
                            let current_dir = props.sort_direction;
                            let sort_label: gpui_kit::SharedString = format!(
                                "Sort: {} ({})",
                                current_by.label(),
                                current_dir.label(current_by)
                            )
                            .into();
                            let sort_icon = match current_dir {
                                SortDirection::Ascending => IconName::ArrowUpNarrowWide,
                                SortDirection::Descending => IconName::ArrowDownWideNarrow,
                            };
                            this.content(
                                Button::new("toolbar-sort")
                                    .debug_selector(|| "toolbar-sort".into())
                                    .icon(control_icon(sort_icon))
                                    .ghost()
                                    .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                                    .rounded(ButtonRounded::Size(button_radius))
                                    .tooltip(sort_label.clone())
                                    .accessibility_label(sort_label)
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        move |mut menu, _, _| {
                                            let on_change_sort = on_change_sort.clone();
                                            menu = menu.check_side(Side::Left).min_w(px(200.));
                                            for by in SortBy::ALL {
                                                let on_change_sort = on_change_sort.clone();
                                                let is_active = current_by == by;
                                                let target_dir = if is_active {
                                                    current_dir.toggle()
                                                } else {
                                                    by.default_direction()
                                                };
                                                menu = menu.item(
                                                    PopupMenuItem::new(by.label())
                                                        .checked(is_active)
                                                        .on_click(move |_, window, cx| {
                                                            on_change_sort(
                                                                by, target_dir, window, cx,
                                                            );
                                                        }),
                                                );
                                            }
                                            if current_by != SortBy::Default {
                                                menu = menu.item(PopupMenuItem::separator());
                                                for dir in [
                                                    SortDirection::Ascending,
                                                    SortDirection::Descending,
                                                ] {
                                                    let on_change_sort = on_change_sort.clone();
                                                    let is_checked = current_dir == dir;
                                                    let label = dir.label(current_by);
                                                    menu = menu.item(
                                                        PopupMenuItem::new(label)
                                                            .checked(is_checked)
                                                            .on_click(move |_, window, cx| {
                                                                on_change_sort(
                                                                    current_by, dir, window, cx,
                                                                );
                                                            }),
                                                    );
                                                }
                                            }
                                            menu
                                        },
                                    ),
                            )
                        })
                })
                .when(props.is_client_decorated, |this| {
                    this.child(toolbar_icon_button(
                        "toolbar-csd-close",
                        IconName::X,
                        "Close",
                        props.radius,
                        move |e, window, cx| {
                            if let Some(on_close) = on_close_window.as_ref() {
                                on_close(e, window, cx);
                            }
                        },
                    ))
                }),
        )
        .into_any_element()
}
