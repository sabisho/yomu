//! Navigation sidebar for Yomu's two-pane application shell.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarGroup, SidebarItem, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::{Collapsible, Icon, Side, Sizable, Size, h_flex, v_flex};
use gpui_kit::gpui::Anchor;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, ObjectFit, Pixels, RenderImage, Styled,
    Window, div, img, px,
};
use yomu::library::CollectionSort;

use super::components::{
    CONTROL_HEIGHT_ACTION, CONTROL_HEIGHT_TOOLBAR, ICON_SIZE_STANDARD, SPACE_SM, TOOLBAR_HEIGHT,
    button_radius, control_icon, open_shortcut_str, settings_shortcut_str, stat_badge,
    toolbar_icon_button,
};
use super::theme::UiColors;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MainView {
    ContinueReading,
    AllManga,
    Details(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarSection {
    #[default]
    ContinueReading,
    AllManga,
}

pub struct SidebarProps {
    pub collapsed: bool,
    pub width: Pixels,
    pub show_narrow_close: bool,
    pub current_section: SidebarSection,
    pub continue_reading_count: usize,
    pub all_manga_count: usize,
    pub collection_sort: CollectionSort,
    pub collections_list: Option<AnyElement>,
    pub collections_max_h: f32,
    pub colors: UiColors,
    pub radius: Pixels,
    pub logo: std::sync::Arc<RenderImage>,
}

#[derive(Clone)]
struct CollectionsBody {
    content: Option<std::rc::Rc<std::cell::RefCell<Option<AnyElement>>>>,
    max_h: f32,
    collapsed: bool,
    colors: UiColors,
}

impl Collapsible for CollectionsBody {
    fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }
}

impl SidebarItem for CollectionsBody {
    fn render(
        self,
        _id: impl Into<ElementId>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> impl IntoElement {
        if let Some(cell) = self.content
            && let Some(list) = cell.borrow_mut().take()
        {
            return div()
                .debug_selector(|| "sidebar-collections-scroll".into())
                .w_full()
                .h(px(self.max_h))
                .overflow_hidden()
                .child(list)
                .into_any_element();
        }
        div()
            .px_2()
            .py_1()
            .child(
                Label::new("No collections yet")
                    .text_xs()
                    .text_color(self.colors.muted),
            )
            .into_any_element()
    }
}

#[derive(Clone)]
enum AppSidebarGroup {
    Menu(SidebarGroup<SidebarMenu>),
    Collections(SidebarGroup<CollectionsBody>),
}

impl Collapsible for AppSidebarGroup {
    fn is_collapsed(&self) -> bool {
        match self {
            Self::Menu(group) => group.is_collapsed(),
            Self::Collections(group) => group.is_collapsed(),
        }
    }

    fn collapsed(self, collapsed: bool) -> Self {
        match self {
            Self::Menu(group) => Self::Menu(group.collapsed(collapsed)),
            Self::Collections(group) => Self::Collections(group.collapsed(collapsed)),
        }
    }
}

impl SidebarItem for AppSidebarGroup {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        match self {
            Self::Menu(group) => group.render(id, window, cx).into_any_element(),
            Self::Collections(group) => div()
                .pt_3()
                .child(group.render(id, window, cx))
                .into_any_element(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    props: SidebarProps,
    on_select: impl Fn(SidebarSection, &mut Window, &mut App) + 'static,
    on_change_collection_sort: impl Fn(CollectionSort, &mut Window, &mut App) + 'static,
    on_settings: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_import_files: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_import_folder: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_close_narrow: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_select = std::rc::Rc::new(on_select);
    let on_change_collection_sort = std::rc::Rc::new(on_change_collection_sort);
    let on_settings = std::rc::Rc::new(on_settings);
    let on_import_files = std::rc::Rc::new(on_import_files);
    let on_import_folder = std::rc::Rc::new(on_import_folder);
    let colors = props.colors;
    let current_sort = props.collection_sort;
    let collections_cell = props
        .collections_list
        .map(|el| std::rc::Rc::new(std::cell::RefCell::new(Some(el))));

    Sidebar::new("app-sidebar")
        .side(Side::Left)
        .w(props.width)
        .collapsible(if props.show_narrow_close {
            SidebarCollapsible::None
        } else {
            SidebarCollapsible::Offcanvas
        })
        .collapsed(props.collapsed)
        .header(
            h_flex()
                .h(TOOLBAR_HEIGHT)
                .w_full()
                .when(cfg!(target_os = "macos"), |s| s.pl(px(80.)))
                .when(!cfg!(target_os = "macos"), |s| s.px_2())
                .items_center()
                .when(props.show_narrow_close, |s| s.justify_between())
                .when(!props.collapsed, |this| {
                    this.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .size(px(24.))
                                    .rounded(button_radius(props.radius, px(24.)))
                                    .overflow_hidden()
                                    .flex_none()
                                    .child(
                                        img(props.logo.clone())
                                            .size_full()
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_col()
                                    .gap(px(1.))
                                    .child(
                                        Label::new("Yomu")
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(colors.accent),
                                    )
                                    .child(
                                        Label::new("Manga & Comic Reader")
                                            .text_xs()
                                            .text_color(colors.muted),
                                    ),
                            ),
                    )
                    .when(props.show_narrow_close, |this| {
                        this.child(
                            toolbar_icon_button(
                                "sidebar-narrow-close",
                                IconName::PanelLeft,
                                "Hide sidebar",
                                props.radius,
                                on_close_narrow,
                            )
                            .debug_selector(|| "sidebar-narrow-close".into()),
                        )
                    })
                })
                .when(props.collapsed, |this| {
                    this.justify_center().child(
                        div()
                            .size(px(24.))
                            .rounded(button_radius(props.radius, px(24.)))
                            .overflow_hidden()
                            .child(img(props.logo).size_full().object_fit(ObjectFit::Contain)),
                    )
                }),
        )
        .child(AppSidebarGroup::Menu(
            SidebarGroup::new("LIBRARY")
                .collapsed(props.collapsed)
                .child(
                    SidebarMenu::new()
                        .child(
                            SidebarMenuItem::new("Continue Reading")
                                .icon(control_icon(IconName::Clock))
                                .active(props.current_section == SidebarSection::ContinueReading)
                                .on_click({
                                    let on_select = on_select.clone();
                                    move |_, window, cx| {
                                        on_select(SidebarSection::ContinueReading, window, cx)
                                    }
                                })
                                .when(props.continue_reading_count > 0, |this| {
                                    let count = props.continue_reading_count;
                                    let is_active =
                                        props.current_section == SidebarSection::ContinueReading;
                                    this.suffix(move |_, _| stat_badge(count, is_active))
                                }),
                        )
                        .child(
                            SidebarMenuItem::new("All Manga")
                                .icon(control_icon(IconName::LayoutGrid))
                                .active(props.current_section == SidebarSection::AllManga)
                                .on_click({
                                    let on_select = on_select.clone();
                                    move |_, window, cx| {
                                        on_select(SidebarSection::AllManga, window, cx)
                                    }
                                })
                                .when(props.all_manga_count > 0, |this| {
                                    let count = props.all_manga_count;
                                    let is_active =
                                        props.current_section == SidebarSection::AllManga;
                                    this.suffix(move |_, _| stat_badge(count, is_active))
                                }),
                        ),
                ),
        ))
        .when(!props.collapsed, |sidebar| {
            let sort_cb = on_change_collection_sort.clone();
            let sort_tooltip: gpui_kit::SharedString =
                format!("Sort collections: {}", current_sort.label()).into();
            let sort_radius = button_radius(props.radius, CONTROL_HEIGHT_TOOLBAR);
            let sort_icon = match current_sort {
                CollectionSort::NameAsc => IconName::ArrowUpNarrowWide,
                CollectionSort::NameDesc
                | CollectionSort::RecentlyAdded
                | CollectionSort::RecentlyRead
                | CollectionSort::BookCount => IconName::ArrowDownWideNarrow,
            };
            sidebar.child(AppSidebarGroup::Collections(
                SidebarGroup::new("COLLECTIONS")
                    .collapsed(props.collapsed)
                    .suffix(move |_, _| {
                        let sort_cb = sort_cb.clone();
                        div()
                            .debug_selector(|| "collections-sort-btn".into())
                            .child(
                                Button::new("collections-sort-btn")
                                    .ghost()
                                    .with_size(Size::Size(CONTROL_HEIGHT_TOOLBAR))
                                    .rounded(ButtonRounded::Size(sort_radius))
                                    .icon(control_icon(sort_icon))
                                    .tooltip(sort_tooltip.clone())
                                    .accessibility_label(sort_tooltip.clone())
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        move |mut menu, _, _| {
                                            menu = menu.check_side(Side::Left).min_w(px(170.));
                                            for sort_opt in CollectionSort::ALL {
                                                let sort_cb = sort_cb.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(sort_opt.label())
                                                        .checked(sort_opt == current_sort)
                                                        .on_click(move |_, window, cx| {
                                                            sort_cb(sort_opt, window, cx);
                                                        }),
                                                );
                                            }
                                            menu
                                        },
                                    ),
                            )
                    })
                    .child(CollectionsBody {
                        content: collections_cell,
                        max_h: props.collections_max_h,
                        collapsed: props.collapsed,
                        colors,
                    }),
            ))
        })
        .footer({
            let on_settings = on_settings.clone();
            let on_import_files = on_import_files.clone();
            let on_import_folder = on_import_folder.clone();
            let button_r = button_radius(props.radius, CONTROL_HEIGHT_ACTION);

            let import_btn = div()
                .when(!props.collapsed, |this| this.w_full())
                .debug_selector(|| "add-files".into())
                .child({
                    let mut btn = Button::new("sidebar-import-btn")
                        .ghost()
                        .rounded(ButtonRounded::Size(button_r))
                        .tooltip(format!("Import manga ({})", open_shortcut_str()))
                        .tooltip_placement(gpui_kit::component::Placement::Right)
                        .accessibility_label("Import manga");

                    if props.collapsed {
                        btn = btn
                            .size(CONTROL_HEIGHT_ACTION)
                            .icon(control_icon(IconName::Plus));
                    } else {
                        btn = btn.w_full().h(CONTROL_HEIGHT_ACTION).px_2().child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Plus).size(ICON_SIZE_STANDARD))
                                .child(Label::new("Import").text_sm()),
                        );
                    }

                    btn.dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _, _| {
                        let on_import_files = on_import_files.clone();
                        let on_import_folder = on_import_folder.clone();
                        menu = menu
                            .min_w(px(180.))
                            .item(
                                PopupMenuItem::new("Import Files…")
                                    .icon(IconName::FilePlus)
                                    .on_click(move |e, window, cx| on_import_files(e, window, cx)),
                            )
                            .item(
                                PopupMenuItem::new("Import Folder…")
                                    .icon(IconName::FolderPlus)
                                    .on_click(move |e, window, cx| on_import_folder(e, window, cx)),
                            );
                        menu
                    })
                });

            let settings_btn = div()
                .when(!props.collapsed, |this| this.w_full())
                .debug_selector(|| "sidebar-settings-btn".into())
                .child({
                    let mut btn = Button::new("sidebar-settings-btn")
                        .ghost()
                        .rounded(ButtonRounded::Size(button_r))
                        .tooltip(format!("Settings ({})", settings_shortcut_str()))
                        .tooltip_placement(gpui_kit::component::Placement::Right)
                        .accessibility_label("Settings");

                    if props.collapsed {
                        btn = btn
                            .size(CONTROL_HEIGHT_ACTION)
                            .icon(control_icon(IconName::Settings));
                    } else {
                        btn = btn.w_full().h(CONTROL_HEIGHT_ACTION).px_2().child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Settings).size(ICON_SIZE_STANDARD))
                                .child(Label::new("Settings").text_sm()),
                        );
                    }

                    btn.on_click(move |e, window, cx| on_settings(e, window, cx))
                });

            v_flex()
                .w_full()
                .pt_2()
                .gap(SPACE_SM)
                .border_t_1()
                .border_color(colors.border)
                .when(!props.collapsed, |this| this.items_start())
                .when(props.collapsed, |this| this.items_center())
                .child(import_btn)
                .child(settings_btn)
        })
        .into_any_element()
}
